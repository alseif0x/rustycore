// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Per-entity SmartAI interpreter (`SmartScript.{h,cpp}`, Part-2 Wave P2.2a / #48).

use std::collections::{HashMap, HashSet};

use rand::{Rng, SeedableRng, rngs::StdRng};
use wow_core::ObjectGuid;

use super::action_output::{SmartActionOutput, SmartEventContext};
pub(super) use super::conditions::initial_timer_ms;
use super::conditions::{
    PollingEvalResult, difficulty_matches, evaluate_polling_event_like_cpp,
    event_condition_matches, phase_matches,
};
use super::types::{
    SmartEventType, SmartReactState, SmartScriptHolder, SmartScriptStore, smart_event_flags,
};

const MAX_LINK_DEPTH: usize = 32;

#[derive(Clone, Debug)]
pub(super) struct RuntimeEvent {
    pub(super) holder: SmartScriptHolder,
    pub(super) timer_ms: u32,
    pub(super) active: bool,
    pub(super) run_once: bool,
}

#[derive(Clone, Debug)]
pub(super) struct TimedEvent {
    pub(super) id: u32,
    pub(super) timer_ms: u32,
    pub(super) repeat_min_ms: u32,
    pub(super) repeat_max_ms: u32,
    pub(super) chance: u32,
    pub(super) active: bool,
}

#[derive(Clone, Debug)]
pub(super) struct ActiveActionList {
    pub(super) events: Vec<RuntimeEvent>,
    pub(super) stop_after_combat: bool,
    /// 0 = OOC only, 1 = IC only, 2 = Always.
    pub(super) timer_update_type: u32,
}

/// Canonical per-entity SmartAI state machine (`SmartScript`).
#[derive(Clone, Debug)]
pub struct SmartScriptRuntime {
    events: Vec<RuntimeEvent>,
    pub(super) event_phase: u32,
    in_combat: bool,
    pub(super) allow_combat_movement: bool,
    pub(super) auto_attack: bool,
    pub(super) disable_evade: bool,
    pub(super) invincibility_hp_level: u32,
    pub(super) react_state: SmartReactState,
    pub(super) counters: HashMap<u32, u32>,
    pub(super) stored_targets: HashMap<u32, Vec<ObjectGuid>>,
    pub(super) timed_events: Vec<TimedEvent>,
    pub(super) action_list: Option<ActiveActionList>,
    pub(super) pending_action_list_truncate_after: Option<u32>,
    pub(super) last_invoker: Option<ObjectGuid>,
    pub(super) action_list_invoker: Option<ObjectGuid>,
    pub(super) owner_entry: u32,
    use_text_timer: bool,
    text_timer_ms: u32,
    last_text_id: u32,
    talker_entry: u32,
    pub(super) rng: StdRng,
}

impl SmartScriptRuntime {
    #[must_use]
    pub fn new(script_rows: &[SmartScriptHolder], seed: u64) -> Self {
        let mut rng = StdRng::seed_from_u64(seed);
        let owner_entry = script_rows
            .first()
            .and_then(|r| u32::try_from(r.entry_or_guid).ok())
            .unwrap_or(0);
        let events = script_rows
            .iter()
            .cloned()
            .map(|holder| {
                let timer_ms = initial_timer_ms(&holder, &mut rng);
                RuntimeEvent {
                    holder,
                    timer_ms,
                    active: true,
                    run_once: false,
                }
            })
            .collect();
        Self {
            events,
            event_phase: 0,
            in_combat: false,
            allow_combat_movement: true,
            auto_attack: true,
            disable_evade: false,
            invincibility_hp_level: 0,
            react_state: SmartReactState::Aggressive,
            counters: HashMap::new(),
            stored_targets: HashMap::new(),
            timed_events: Vec::new(),
            action_list: None,
            pending_action_list_truncate_after: None,
            last_invoker: None,
            action_list_invoker: None,
            owner_entry,
            use_text_timer: false,
            text_timer_ms: 0,
            last_text_id: 0,
            talker_entry: 0,
            rng,
        }
    }

    /// Set the canonical owning creature entry (needed when scripts are keyed by negative `-spawn_id`).
    pub fn set_owner_entry_like_cpp(&mut self, entry: u32) {
        self.owner_entry = entry;
    }

    /// C++ `SmartScript::ProcessAction(SMART_ACTION_TALK)` (`SmartScript.cpp:323-327`):
    /// arms the `SMART_EVENT_TEXT_OVER` countdown timer.
    pub fn arm_text_timer_like_cpp(&mut self, group_id: u32, talker_entry: u32, duration_ms: u32) {
        self.last_text_id = group_id;
        self.talker_entry = talker_entry;
        self.text_timer_ms = duration_ms;
        self.use_text_timer = true;
    }

    #[must_use]
    pub fn phase(&self) -> u32 {
        self.event_phase
    }

    #[must_use]
    pub fn counter(&self, id: u32) -> u32 {
        self.counters.get(&id).copied().unwrap_or(0)
    }

    #[must_use]
    pub fn allow_combat_movement(&self) -> bool {
        self.allow_combat_movement
    }

    #[must_use]
    pub fn auto_attack(&self) -> bool {
        self.auto_attack
    }

    #[must_use]
    pub fn disable_evade(&self) -> bool {
        self.disable_evade
    }

    #[must_use]
    pub fn invincibility_hp_level(&self) -> u32 {
        self.invincibility_hp_level
    }

    #[must_use]
    pub fn react_state(&self) -> SmartReactState {
        self.react_state
    }

    #[must_use]
    pub fn stored_targets(&self, var_id: u32) -> &[ObjectGuid] {
        self.stored_targets
            .get(&var_id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Returns `None` when `var_id` has never been stored, matching C++
    /// `SmartScript::GetStoredTargetVector` returning `nullptr`.
    #[must_use]
    pub fn stored_targets_opt(&self, var_id: u32) -> Option<&[ObjectGuid]> {
        self.stored_targets.get(&var_id).map(Vec::as_slice)
    }

    /// Replaces the stored target list for `var_id` (`SmartScript::StoreTargetList`).
    pub fn set_stored_targets(&mut self, var_id: u32, targets: Vec<ObjectGuid>) {
        self.stored_targets.insert(var_id, targets);
    }

    /// Append a synthetic delayed event (C++ `mStoredEvents`, `SmartScript.cpp:2138-2164`).
    /// Safe during `on_update`/`process_events_for` because both iterate `0..initial_len`.
    pub(super) fn push_stored_event(&mut self, holder: SmartScriptHolder) {
        let timer_ms = initial_timer_ms(&holder, &mut self.rng);
        self.events.push(RuntimeEvent {
            holder,
            timer_ms,
            active: true,
            run_once: false,
        });
    }

    pub fn set_in_combat(&mut self, in_combat: bool) {
        self.in_combat = in_combat;
        if !in_combat
            && self
                .action_list
                .as_ref()
                .is_some_and(|al| al.stop_after_combat)
        {
            self.action_list = None;
            self.action_list_invoker = None;
            self.pending_action_list_truncate_after = None;
        }
    }

    /// C++ `SmartScript::OnInitialize`: fires `SMART_EVENT_AI_INIT` + `SMART_EVENT_JUST_CREATED`.
    pub fn on_initialize(
        &mut self,
        store: Option<&SmartScriptStore>,
        ctx: &SmartEventContext,
    ) -> Vec<SmartActionOutput> {
        let mut out = self.process_events_for(SmartEventType::AiInit, ctx, store);
        out.extend(self.process_events_for(SmartEventType::JustCreated, ctx, store));
        out
    }

    /// C++ `SmartAI::OnGameEvent` (`SmartAI.cpp:864-867`) &
    /// `SmartGameObjectAI::OnGameEvent` (`SmartAI.cpp:1073-1076`): fires
    /// `SMART_EVENT_GAME_EVENT_START` (`68`) or `SMART_EVENT_GAME_EVENT_END` (`69`)
    /// with `var0 = event_id`.
    pub fn on_game_event_like_cpp(
        &mut self,
        activate: bool,
        event_id: u16,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
    ) -> Vec<SmartActionOutput> {
        let mut event_ctx = ctx.clone();
        event_ctx.var0 = u32::from(event_id);
        let event_type = if activate {
            SmartEventType::GameEventStart
        } else {
            SmartEventType::GameEventEnd
        };
        self.process_events_for(event_type, &event_ctx, store)
    }

    /// C++ `SmartAI::OnSpellClick(Unit* clicker, bool spellClickHandled)`
    /// (`SmartAI.cpp:869-875`): dispatches `SMART_EVENT_ON_SPELLCLICK` (`73`)
    /// with `clicker` as the invoker only when `spell_click_handled` is true.
    pub fn on_spell_click_like_cpp(
        &mut self,
        clicker: ObjectGuid,
        spell_click_handled: bool,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
    ) -> Vec<SmartActionOutput> {
        if !spell_click_handled {
            return Vec::new();
        }
        let mut event_ctx = ctx.clone();
        event_ctx.invoker = Some(clicker);
        event_ctx.is_player_invoker = clicker.is_player();
        self.process_events_for(SmartEventType::OnSpellClick, &event_ctx, store)
    }

    /// C++ `SmartAI::OnQuestAccept` / `SmartGameObjectAI::OnQuestAccept`
    /// (`SmartAI.cpp:766-769, 1039-1042`, `SMART_EVENT_ACCEPTED_QUEST = 19`).
    pub fn on_accepted_quest_like_cpp(
        &mut self,
        player: ObjectGuid,
        quest_id: u32,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
    ) -> Vec<SmartActionOutput> {
        let mut event_ctx = ctx.clone();
        event_ctx.invoker = Some(player);
        event_ctx.is_player_invoker = player.is_player();
        event_ctx.var0 = quest_id;
        event_ctx.var1 = 0;
        self.process_events_for(SmartEventType::AcceptedQuest, &event_ctx, store)
    }

    /// C++ `SmartAI::OnQuestReward` / `SmartGameObjectAI::OnQuestReward`
    /// (`SmartAI.cpp:771-774, 1045-1048`, `SMART_EVENT_REWARD_QUEST = 20`).
    pub fn on_reward_quest_like_cpp(
        &mut self,
        player: ObjectGuid,
        quest_id: u32,
        reward_opt: u32,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
    ) -> Vec<SmartActionOutput> {
        let mut event_ctx = ctx.clone();
        event_ctx.invoker = Some(player);
        event_ctx.is_player_invoker = player.is_player();
        event_ctx.var0 = quest_id;
        event_ctx.var1 = reward_opt;
        self.process_events_for(SmartEventType::RewardQuest, &event_ctx, store)
    }

    /// C++ `SmartAI::OnGossipHello` (`SmartAI.cpp:747-752`),
    /// `SmartGameObjectAI::OnGossipHello` (`SmartAI.cpp:1017-1022`), and
    /// `SmartGameObjectAI::OnReportUse` (`SmartAI.cpp:1050-1055`, `report_use = true`):
    /// dispatches `SMART_EVENT_GOSSIP_HELLO` (`64`) with `var0 = u32::from(report_use)`.
    pub fn on_gossip_hello_like_cpp(
        &mut self,
        player: ObjectGuid,
        report_use: bool,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
    ) -> Vec<SmartActionOutput> {
        let mut event_ctx = ctx.clone();
        event_ctx.invoker = Some(player);
        event_ctx.is_player_invoker = player.is_player();
        event_ctx.var0 = u32::from(report_use);
        event_ctx.var1 = 0;
        self.process_events_for(SmartEventType::GossipHello, &event_ctx, store)
    }

    /// C++ `SmartAI::OnGossipSelect` (`SmartAI.cpp:754-759`) and
    /// `SmartGameObjectAI::OnGossipSelect` (`SmartAI.cpp:1025-1030`):
    /// dispatches `SMART_EVENT_GOSSIP_SELECT` (`62`) with `var0 = menu_id` and
    /// `var1 = gossip_list_id` (`OrderIndex`).
    pub fn on_gossip_select_like_cpp(
        &mut self,
        player: ObjectGuid,
        menu_id: u32,
        gossip_list_id: u32,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
    ) -> Vec<SmartActionOutput> {
        let mut event_ctx = ctx.clone();
        event_ctx.invoker = Some(player);
        event_ctx.is_player_invoker = player.is_player();
        event_ctx.var0 = menu_id;
        event_ctx.var1 = gossip_list_id;
        self.process_events_for(SmartEventType::GossipSelect, &event_ctx, store)
    }

    /// C++ `SmartAI::ReceiveEmote` (`SmartAI.cpp:635-638`): dispatches
    /// `SMART_EVENT_RECEIVE_EMOTE` (`22`) with `var0 = text_emote_id`.
    pub fn on_receive_emote_like_cpp(
        &mut self,
        player: ObjectGuid,
        text_emote_id: u32,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
    ) -> Vec<SmartActionOutput> {
        let mut event_ctx = ctx.clone();
        event_ctx.invoker = Some(player);
        event_ctx.is_player_invoker = player.is_player();
        event_ctx.var0 = text_emote_id;
        event_ctx.var1 = 0;
        self.process_events_for(SmartEventType::ReceiveEmote, &event_ctx, store)
    }

    /// C++ `SmartAI::SpellHit` (`SmartAI.cpp:594-597`) and
    /// `SmartGameObjectAI::SpellHit` (`SmartAI.cpp:1088-1091`): dispatches
    /// `SMART_EVENT_SPELLHIT` (`8`) with `var0 = spell_id`, `var1 = school_mask`.
    pub fn on_spell_hit_like_cpp(
        &mut self,
        caster: Option<ObjectGuid>,
        spell_id: u32,
        school_mask: u32,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
    ) -> Vec<SmartActionOutput> {
        if spell_id == 0 {
            return Vec::new();
        }
        let mut event_ctx = ctx.clone();
        event_ctx.invoker = caster;
        event_ctx.is_player_invoker = caster.is_some_and(|g| g.is_player());
        event_ctx.var0 = spell_id;
        event_ctx.var1 = school_mask;
        self.process_events_for(SmartEventType::SpellHit, &event_ctx, store)
    }

    /// C++ `SmartAI::SpellHitTarget` (`SmartAI.cpp:599-602`): dispatches
    /// `SMART_EVENT_SPELLHIT_TARGET` (`31`) with `var0 = spell_id`, `var1 = school_mask`.
    pub fn on_spell_hit_target_like_cpp(
        &mut self,
        target: ObjectGuid,
        spell_id: u32,
        school_mask: u32,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
    ) -> Vec<SmartActionOutput> {
        if spell_id == 0 {
            return Vec::new();
        }
        let mut event_ctx = ctx.clone();
        event_ctx.invoker = Some(target);
        event_ctx.is_player_invoker = target.is_player();
        event_ctx.var0 = spell_id;
        event_ctx.var1 = school_mask;
        self.process_events_for(SmartEventType::SpellHitTarget, &event_ctx, store)
    }

    /// C++ `SmartAI::HealReceived` (`SmartAI.cpp:630-633`): dispatches
    /// `SMART_EVENT_RECEIVE_HEAL` (`53`) with `var0 = heal_amount`.
    pub fn on_receive_heal_like_cpp(
        &mut self,
        healer: Option<ObjectGuid>,
        heal_amount: u32,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
    ) -> Vec<SmartActionOutput> {
        let mut event_ctx = ctx.clone();
        event_ctx.invoker = healer;
        event_ctx.is_player_invoker = healer.is_some_and(|g| g.is_player());
        event_ctx.var0 = heal_amount;
        event_ctx.var1 = 0;
        self.process_events_for(SmartEventType::ReceiveHeal, &event_ctx, store)
    }

    /// C++ `SmartAI::KilledUnit` (`SmartAI.cpp:556-559`): dispatches
    /// `SMART_EVENT_KILL` (`5`) with `invoker = victim`, `is_player_invoker = victim_is_player`,
    /// and `var0 = victim_entry` (`0` for players).
    pub fn on_kill_like_cpp(
        &mut self,
        victim: ObjectGuid,
        victim_is_player: bool,
        victim_entry: u32,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
    ) -> Vec<SmartActionOutput> {
        let mut event_ctx = ctx.clone();
        event_ctx.invoker = Some(victim);
        event_ctx.is_player_invoker = victim_is_player;
        event_ctx.var0 = if victim_is_player { 0 } else { victim_entry };
        event_ctx.var1 = 0;
        self.process_events_for(SmartEventType::Kill, &event_ctx, store)
    }

    /// Report which lazy world queries (`friendly_units`, `distance_creatures`,
    /// `distance_gameobjects`) this runtime's active script rows require on `on_update`.
    #[must_use]
    pub fn needs_polling_world_queries_like_cpp(&self) -> (bool, bool, bool) {
        let (mut friendly, mut dist_creature, mut dist_go) = (false, false, false);
        for ev in &self.events {
            if !ev.active || ev.run_once {
                continue;
            }
            match ev.holder.event() {
                Some(
                    SmartEventType::FriendlyHealthPct
                    | SmartEventType::FriendlyIsCc
                    | SmartEventType::FriendlyMissingBuff,
                ) => friendly = true,
                Some(SmartEventType::DistanceCreature) => dist_creature = true,
                Some(SmartEventType::DistanceGameObject) => dist_go = true,
                _ => {}
            }
        }
        (friendly, dist_creature, dist_go)
    }

    /// C++ `SmartScript::OnReset`: resets phase/timers (except `DONT_RESET`) and fires `SMART_EVENT_RESET`.
    pub fn on_reset(
        &mut self,
        store: Option<&SmartScriptStore>,
        ctx: &SmartEventContext,
    ) -> Vec<SmartActionOutput> {
        self.event_phase = 0;
        self.in_combat = false;
        for ev in &mut self.events {
            if (ev.holder.event_flags & smart_event_flags::DONT_RESET) == 0 {
                ev.run_once = false;
                ev.active = true;
                ev.timer_ms = initial_timer_ms(&ev.holder, &mut self.rng);
            }
        }
        self.timed_events.clear();
        if self
            .action_list
            .as_ref()
            .is_some_and(|al| al.stop_after_combat)
        {
            self.action_list = None;
            self.action_list_invoker = None;
            self.pending_action_list_truncate_after = None;
        }
        self.process_events_for(SmartEventType::Reset, ctx, store)
    }

    /// C++ `SmartScript::OnUpdate`: advances active action lists, event timers, and timed events.
    pub fn on_update(
        &mut self,
        diff_ms: u32,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
    ) -> Vec<SmartActionOutput> {
        let mut out = Vec::new();
        // Tick any previously started TimedActionList before events that may start a new one.
        self.update_action_list(diff_ms, ctx, store, &mut out);

        let len = self.events.len();
        for idx in 0..len {
            let Some(ev_type) = self.events[idx].holder.event() else {
                continue;
            };
            if !self.events[idx].active || self.events[idx].run_once {
                continue;
            }
            if !phase_matches(self.event_phase, self.events[idx].holder.event_phase_mask) {
                continue;
            }
            if !difficulty_matches(&self.events[idx].holder, ctx.difficulty_id) {
                continue;
            }
            if matches!(
                ev_type,
                SmartEventType::SummonedUnit
                    | SmartEventType::SummonDespawned
                    | SmartEventType::SummonedUnitDies
                    | SmartEventType::AcceptedQuest
                    | SmartEventType::RewardQuest
                    | SmartEventType::ReceiveEmote
                    | SmartEventType::Kill
                    | SmartEventType::SpellHit
                    | SmartEventType::SpellHitTarget
                    | SmartEventType::ReceiveHeal
                    | SmartEventType::Damaged
                    | SmartEventType::DamagedTarget
                    | SmartEventType::OnSpellStart
                    | SmartEventType::OnSpellCast
                    | SmartEventType::OnSpellFailed
            ) {
                self.events[idx].timer_ms = self.events[idx].timer_ms.saturating_sub(diff_ms);
                continue;
            }
            if ctx.is_charmed
                && (self.events[idx].holder.event_flags & smart_event_flags::WHILE_CHARMED) == 0
            {
                continue;
            }
            let tick_eligible = match ev_type {
                SmartEventType::UpdateIc
                | SmartEventType::HealthPct
                | SmartEventType::ManaPct
                | SmartEventType::Range
                | SmartEventType::VictimCasting
                | SmartEventType::FriendlyHealthPct
                | SmartEventType::FriendlyIsCc => self.in_combat,
                SmartEventType::UpdateOoc => !self.in_combat,
                SmartEventType::Update
                | SmartEventType::HasAura
                | SmartEventType::TargetBuffed
                | SmartEventType::FriendlyMissingBuff
                | SmartEventType::DistanceCreature
                | SmartEventType::DistanceGameObject => true,
                _ => false,
            };
            if !tick_eligible {
                continue;
            }
            if self.events[idx].timer_ms > diff_ms {
                self.events[idx].timer_ms -= diff_ms;
                continue;
            }
            self.events[idx].timer_ms = 0;

            match evaluate_polling_event_like_cpp(ev_type, &self.events[idx].holder, ctx) {
                PollingEvalResult::Skip => continue,
                PollingEvalResult::MissBackoff { min_ms, max_ms } => {
                    self.events[idx].timer_ms = roll_range(&mut self.rng, min_ms, max_ms);
                    continue;
                }
                PollingEvalResult::Matched { override_invoker } => {
                    let effective_invoker = override_invoker.or(ctx.invoker);
                    let holder = &self.events[idx].holder;
                    // C++ `SmartScript::ProcessTimedAction` (`SmartScript.cpp:2546-2553`):
                    // if `CONDITION_SOURCE_TYPE_SMART_EVENT` fails, skip firing and re-check
                    // after `min(repeatMin, 5000)` instead of waiting the full repeat timer.
                    if let Some(filter) = &ctx.condition_filter
                        && !filter.meets(
                            holder.entry_or_guid,
                            holder.event_id,
                            holder.source_type as u32,
                            effective_invoker,
                        )
                    {
                        let repeat_min = polling_repeat_min_ms_like_cpp(holder);
                        self.events[idx].timer_ms = repeat_min.min(5_000);
                        continue;
                    }
                    if let Some(inv) = override_invoker {
                        let mut matched_ctx = ctx.clone();
                        matched_ctx.invoker = Some(inv);
                        matched_ctx.is_player_invoker = inv.is_player();
                        self.last_invoker = Some(inv);
                        self.fire_event_at(idx, &matched_ctx, store, &mut out);
                    } else {
                        self.fire_event_at(idx, ctx, store, &mut out);
                    }
                }
            }
        }

        // Advance user-created timed events (SMART_ACTION_CREATE_TIMED_EVENT).
        let mut fired_timed_ids = Vec::new();
        for te in &mut self.timed_events {
            if !te.active {
                continue;
            }
            if te.timer_ms > diff_ms {
                te.timer_ms -= diff_ms;
                continue;
            }
            if te.chance >= 100 || self.rng.gen_range(0..100) < te.chance {
                fired_timed_ids.push(te.id);
            }
            if te.repeat_max_ms > 0 {
                te.timer_ms = roll_range(&mut self.rng, te.repeat_min_ms, te.repeat_max_ms);
            } else {
                te.active = false;
            }
        }
        self.timed_events.retain(|te| te.active);
        for id in fired_timed_ids {
            let mut t_ctx = ctx.clone();
            t_ctx.var0 = id;
            out.extend(self.process_events_for(SmartEventType::TimedEventTriggered, &t_ctx, store));
        }

        // C++ `SmartScript::OnUpdate` (`SmartScript.cpp:3872-3884`): strict `mTextTimer < diff`;
        // clear timer state before firing `SMART_EVENT_TEXT_OVER` so chained `Talk` can re-arm.
        if self.use_text_timer {
            if self.text_timer_ms < diff_ms {
                let text_id = self.last_text_id;
                let talker_entry = self.talker_entry;
                self.last_text_id = 0;
                self.talker_entry = 0;
                self.text_timer_ms = 0;
                self.use_text_timer = false;
                let mut text_ctx = ctx.clone();
                text_ctx.invoker = None;
                text_ctx.is_player_invoker = false;
                text_ctx.var0 = text_id;
                text_ctx.var1 = talker_entry;
                out.extend(self.process_events_for(SmartEventType::TextOver, &text_ctx, store));
            } else {
                self.text_timer_ms -= diff_ms;
            }
        }

        out
    }

    /// C++ `SmartScript::ProcessEventsFor`: evaluate all script rows listening to `event_type`.
    pub fn process_events_for(
        &mut self,
        event_type: SmartEventType,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
    ) -> Vec<SmartActionOutput> {
        if ctx.invoker.is_some() {
            self.last_invoker = ctx.invoker;
        }
        let mut out = Vec::new();
        let len = self.events.len();
        for idx in 0..len {
            let holder = &self.events[idx].holder;
            if holder.event() != Some(event_type) {
                continue;
            }
            if !self.events[idx].active
                || self.events[idx].run_once
                || self.events[idx].timer_ms > 0
            {
                continue;
            }
            if !phase_matches(self.event_phase, holder.event_phase_mask) {
                continue;
            }
            if !difficulty_matches(holder, ctx.difficulty_id) {
                continue;
            }
            // C++ `SmartScript::ProcessEvent` (`SmartScript.cpp:3020-3021`):
            // charmed creatures skip events unless `SMART_EVENT_FLAG_WHILE_CHARMED` is set.
            if ctx.is_charmed && (holder.event_flags & smart_event_flags::WHILE_CHARMED) == 0 {
                continue;
            }
            // C++ `SmartScript::ProcessEventsFor` (`SmartScript.cpp:258`):
            // evaluate `CONDITION_SOURCE_TYPE_SMART_EVENT` before `ProcessEvent`.
            if let Some(filter) = &ctx.condition_filter
                && !filter.meets(
                    holder.entry_or_guid,
                    holder.event_id,
                    holder.source_type as u32,
                    ctx.invoker,
                )
            {
                continue;
            }
            if !event_condition_matches(event_type, holder, ctx) {
                continue;
            }
            self.fire_event_at(idx, ctx, store, &mut out);
        }
        out
    }

    fn fire_event_at(
        &mut self,
        idx: usize,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
        out: &mut Vec<SmartActionOutput>,
    ) {
        let chance = self.events[idx].holder.event_chance;
        if chance < 100 && self.rng.gen_range(0..100) >= chance {
            self.recalc_timer_at(idx);
            return;
        }
        if (self.events[idx].holder.event_flags & smart_event_flags::NOT_REPEATABLE) != 0 {
            self.events[idx].run_once = true;
        } else {
            self.recalc_timer_at(idx);
        }
        let holder = self.events[idx].holder.clone();
        self.execute_action(&holder, ctx, store, out);

        // Follow SMART_EVENT_LINK chains (with cycle guard).
        let mut next_link = holder.link;
        let mut visited = HashSet::new();
        visited.insert(holder.event_id);
        for _ in 0..MAX_LINK_DEPTH {
            if next_link == 0 || !visited.insert(next_link) {
                break;
            }
            let Some(linked) = self
                .events
                .iter()
                .find(|e| {
                    e.holder.event_id == next_link && e.holder.event() == Some(SmartEventType::Link)
                })
                .map(|e| e.holder.clone())
            else {
                break;
            };
            self.execute_action(&linked, ctx, store, out);
            next_link = linked.link;
        }
    }

    fn recalc_timer_at(&mut self, idx: usize) {
        let p = self.events[idx].holder.event_params;
        match self.events[idx].holder.event() {
            Some(
                SmartEventType::UpdateIc
                | SmartEventType::UpdateOoc
                | SmartEventType::Update
                | SmartEventType::HealthPct
                | SmartEventType::ManaPct
                | SmartEventType::Range
                | SmartEventType::HasAura
                | SmartEventType::TargetBuffed
                | SmartEventType::FriendlyHealthPct
                | SmartEventType::FriendlyMissingBuff,
            ) => {
                let (min_ms, max_ms) = (p[2], p[3]);
                if max_ms > 0 {
                    self.events[idx].timer_ms = roll_range(&mut self.rng, min_ms, max_ms);
                } else {
                    self.events[idx].run_once = true;
                }
            }
            Some(SmartEventType::VictimCasting) => {
                // C++ `targetCasting`: `p[0] = repeatMin`, `p[1] = repeatMax`, `p[2] = spellId`.
                if p[1] > 0 {
                    self.events[idx].timer_ms = roll_range(&mut self.rng, p[0], p[1]);
                } else {
                    self.events[idx].run_once = true;
                }
            }
            Some(SmartEventType::FriendlyIsCc) => {
                // C++ `friendlyCC`: `p[0] = radius`, `p[1] = repeatMin`, `p[2] = repeatMax`.
                if p[2] > 0 {
                    self.events[idx].timer_ms = roll_range(&mut self.rng, p[1], p[2]);
                } else {
                    self.events[idx].run_once = true;
                }
            }
            Some(SmartEventType::DistanceCreature | SmartEventType::DistanceGameObject) => {
                // C++ `distance`: `p[3] = repeat`.
                if p[3] > 0 {
                    self.events[idx].timer_ms = p[3];
                } else {
                    self.events[idx].run_once = true;
                }
            }
            Some(
                SmartEventType::Kill
                | SmartEventType::PassengerBoarded
                | SmartEventType::PassengerRemoved,
            ) => {
                // C++ `SmartScript::ProcessEvent` (`SmartScript.cpp:3213, 3403-3411`):
                // `minMax.repeatMin..repeatMax` / `kill.cooldownMin..Max` live in `param1..param2`.
                self.events[idx].timer_ms = if p[1] > 0 {
                    roll_range(&mut self.rng, p[0], p[1])
                } else {
                    0
                };
            }
            Some(
                SmartEventType::SpellHit
                | SmartEventType::SpellHitTarget
                | SmartEventType::ReceiveHeal
                | SmartEventType::Damaged
                | SmartEventType::DamagedTarget,
            ) => {
                // C++ `SmartScript::ProcessEvent` (`SmartScript.cpp:3225, 3319, 3328`):
                // cooldown min/max live in `param3..param4` (`p[2], p[3]`); `0` stays repeatable
                // unless `SMART_EVENT_FLAG_NOT_REPEATABLE` was handled in `fire_event_at`.
                self.events[idx].timer_ms = if p[3] > 0 {
                    roll_range(&mut self.rng, p[2], p[3])
                } else {
                    0
                };
            }
            Some(
                SmartEventType::SummonedUnit
                | SmartEventType::SummonDespawned
                | SmartEventType::SummonedUnitDies
                | SmartEventType::AcceptedQuest
                | SmartEventType::RewardQuest
                | SmartEventType::ReceiveEmote
                | SmartEventType::OnSpellStart
                | SmartEventType::OnSpellCast
                | SmartEventType::OnSpellFailed,
            ) => {
                // C++ `SmartScript::RecalcTimer` (`SmartScript.cpp:3201, 3240, 3245-3277, 3365-3373`):
                // `param2..param3` are cooldown min/max; `max == 0` stays repeatable
                // unless `SMART_EVENT_FLAG_NOT_REPEATABLE` was handled in `fire_event_at`.
                self.events[idx].timer_ms = if p[2] > 0 {
                    roll_range(&mut self.rng, p[1], p[2])
                } else {
                    0
                };
            }
            _ => {
                // C++ `SmartScript::ProcessEvent` (`SmartScript.cpp:3017, 3161-3197`):
                // reactive events without cooldown params remain repeatable unless
                // `SMART_EVENT_FLAG_NOT_REPEATABLE` was set (handled in `fire_event_at`).
                self.events[idx].timer_ms = 0;
            }
        }
    }

    fn update_action_list(
        &mut self,
        diff_ms: u32,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
        out: &mut Vec<SmartActionOutput>,
    ) {
        let Some(mut al) = self.action_list.take() else {
            return;
        };
        let should_tick = match al.timer_update_type {
            0 => !self.in_combat,
            1 => self.in_combat,
            _ => true,
        };
        if should_tick {
            let mut to_execute = Vec::new();
            for ev in &mut al.events {
                if !ev.active || ev.run_once {
                    continue;
                }
                if ev.timer_ms > diff_ms {
                    ev.timer_ms -= diff_ms;
                    continue;
                }
                ev.timer_ms = 0;
                ev.run_once = true;
                to_execute.push(ev.holder.clone());
            }
            self.pending_action_list_truncate_after = None;
            let mut list_ctx = ctx.clone();
            if self.action_list_invoker.is_some() {
                list_ctx.invoker = self.action_list_invoker;
            }
            for holder in to_execute {
                if self
                    .pending_action_list_truncate_after
                    .is_some_and(|max_id| holder.event_id > max_id)
                {
                    continue;
                }
                self.execute_action(&holder, &list_ctx, store, out);
                if let Some(max_id) = self.pending_action_list_truncate_after {
                    al.events.retain(|ev| ev.holder.event_id <= max_id);
                }
            }
            self.pending_action_list_truncate_after = None;
        }
        if al.events.iter().any(|e| e.active && !e.run_once) && self.action_list.is_none() {
            self.action_list = Some(al);
        } else if self.action_list.is_none() {
            self.action_list_invoker = None;
        }
    }
}

pub(super) fn polling_repeat_min_ms_like_cpp(holder: &SmartScriptHolder) -> u32 {
    let p = holder.event_params;
    match holder.event() {
        Some(SmartEventType::VictimCasting) => p[0],
        Some(SmartEventType::FriendlyIsCc) => p[1],
        Some(SmartEventType::DistanceCreature | SmartEventType::DistanceGameObject) => p[3],
        _ => p[2],
    }
}

pub(super) fn roll_range(rng: &mut StdRng, min_val: u32, max_val: u32) -> u32 {
    if max_val <= min_val {
        min_val
    } else {
        rng.gen_range(min_val..=max_val)
    }
}
