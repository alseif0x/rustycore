// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Reactive C++ SmartAI / SmartGameObjectAI / SmartTrigger / SmartEventTrigger
//! entry-point wrappers on [`SmartScriptRuntime`].

use wow_core::ObjectGuid;

use super::action_output::{SmartActionOutput, SmartEventContext};
use super::engine::SmartScriptRuntime;
use super::types::{SmartEventType, SmartScriptStore};

impl SmartScriptRuntime {
    /// C++ `SmartAI::DamageDealt` (`SmartAI.cpp:645-648`): `SMART_EVENT_DAMAGED_TARGET` (`33`).
    pub fn on_damaged_target_like_cpp(
        &mut self,
        victim: ObjectGuid,
        damage: u32,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
    ) -> Vec<SmartActionOutput> {
        let mut event_ctx = ctx.clone();
        event_ctx.invoker = Some(victim);
        event_ctx.is_player_invoker = victim.is_player();
        event_ctx.var0 = damage;
        event_ctx.var1 = 0;
        self.process_events_for(SmartEventType::DamagedTarget, &event_ctx, store)
    }

    /// C++ `SmartAI::OnSpellStart` (`85`), `OnSpellCast` (`83`), `OnSpellFailed` (`84`)
    /// (`SmartAI.cpp:604-617`, `SmartScript.cpp:3230-3243`).
    pub fn on_spell_lifecycle_like_cpp(
        &mut self,
        event_type: SmartEventType,
        spell_id: u32,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
    ) -> Vec<SmartActionOutput> {
        debug_assert!(matches!(
            event_type,
            SmartEventType::OnSpellStart
                | SmartEventType::OnSpellCast
                | SmartEventType::OnSpellFailed
        ));
        let mut event_ctx = ctx.clone();
        event_ctx.invoker = None;
        event_ctx.is_player_invoker = false;
        event_ctx.var0 = spell_id;
        event_ctx.var1 = 0;
        self.process_events_for(event_type, &event_ctx, store)
    }

    /// C++ `SmartAI::JustReachedHome` (`SmartAI.cpp:520-524`): `OnReset()` then `ReachedHome` (`21`).
    pub fn on_reached_home_like_cpp(
        &mut self,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
    ) -> Vec<SmartActionOutput> {
        let mut out = self.on_reset(store, ctx);
        out.extend(self.process_events_for(SmartEventType::ReachedHome, ctx, store));
        out
    }

    /// C++ `SmartAI::IsSummonedBy` (`SmartAI.cpp:640-643`): `SMART_EVENT_JUST_SUMMONED` (`54`).
    pub fn on_just_summoned_like_cpp(
        &mut self,
        summoner: Option<ObjectGuid>,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
    ) -> Vec<SmartActionOutput> {
        let mut event_ctx = ctx.clone();
        event_ctx.invoker = summoner;
        event_ctx.is_player_invoker = summoner.is_some_and(|g| g.is_player());
        event_ctx.var0 = 0;
        event_ctx.var1 = 0;
        self.process_events_for(SmartEventType::JustSummoned, &event_ctx, store)
    }

    /// C++ `SmartAI::CorpseRemoved` (`SmartAI.cpp:655-658`, `SMART_EVENT_CORPSE_REMOVED = 36`).
    pub fn on_corpse_removed_like_cpp(
        &mut self,
        respawn_delay_secs: u32,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
    ) -> Vec<SmartActionOutput> {
        let mut event_ctx = ctx.clone();
        event_ctx.invoker = None;
        event_ctx.is_player_invoker = false;
        event_ctx.var0 = respawn_delay_secs;
        event_ctx.var1 = 0;
        self.process_events_for(SmartEventType::CorpseRemoved, &event_ctx, store)
    }

    /// C++ `SmartAI::OnDespawn` (`SmartAI.cpp:660-663`, `SMART_EVENT_ON_DESPAWN = 86`).
    pub fn on_despawn_like_cpp(
        &mut self,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
    ) -> Vec<SmartActionOutput> {
        self.process_events_for(SmartEventType::OnDespawn, ctx, store)
    }

    /// C++ `SmartTrigger::OnTrigger` (`SmartAI.cpp:1122`, `SMART_EVENT_AREATRIGGER_ONTRIGGER = 46`).
    pub fn on_area_trigger_like_cpp(
        &mut self,
        player: ObjectGuid,
        trigger_id: u32,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
    ) -> Vec<SmartActionOutput> {
        let mut event_ctx = ctx.clone();
        event_ctx.invoker = Some(player);
        event_ctx.is_player_invoker = player.is_player();
        event_ctx.var0 = trigger_id;
        event_ctx.var1 = 0;
        self.process_events_for(SmartEventType::AreaTriggerOnTrigger, &event_ctx, store)
    }

    /// C++ `SmartEventTrigger::OnTrigger` (`SmartAI.cpp:1248`, `SMART_EVENT_SEND_EVENT_TRIGGER = 87`).
    pub fn on_send_event_trigger_like_cpp(
        &mut self,
        invoker: Option<ObjectGuid>,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
    ) -> Vec<SmartActionOutput> {
        let mut event_ctx = ctx.clone();
        event_ctx.invoker = invoker;
        event_ctx.is_player_invoker = invoker.is_some_and(|g| g.is_player());
        event_ctx.var0 = 0;
        event_ctx.var1 = 0;
        self.process_events_for(SmartEventType::SendEventTrigger, &event_ctx, store)
    }

    /// C++ `SmartGameObjectAI::OnLootStateChanged` (`SmartAI.cpp:1078-1081`, `SMART_EVENT_GO_LOOT_STATE_CHANGED = 70`).
    pub fn on_go_loot_state_changed_like_cpp(
        &mut self,
        loot_state: u32,
        unit: Option<ObjectGuid>,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
    ) -> Vec<SmartActionOutput> {
        let mut event_ctx = ctx.clone();
        event_ctx.invoker = unit;
        event_ctx.is_player_invoker = unit.is_some_and(|g| g.is_player());
        event_ctx.var0 = loot_state;
        event_ctx.var1 = 0;
        self.process_events_for(SmartEventType::GoLootStateChanged, &event_ctx, store)
    }

    /// C++ `SmartGameObjectAI::EventInform` (`SmartAI.cpp:1083-1086`, `SMART_EVENT_GO_EVENT_INFORM = 71`).
    pub fn on_go_event_inform_like_cpp(
        &mut self,
        event_id: u32,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
    ) -> Vec<SmartActionOutput> {
        let mut event_ctx = ctx.clone();
        event_ctx.invoker = None;
        event_ctx.is_player_invoker = false;
        event_ctx.var0 = event_id;
        event_ctx.var1 = 0;
        self.process_events_for(SmartEventType::GoEventInform, &event_ctx, store)
    }

    /// C++ `SmartAI::PassengerBoarded(Unit* who, int8 seatId, bool apply)` (`SmartAI.cpp:665-668`,
    /// `SMART_EVENT_PASSENGER_BOARDED = 27`, `SMART_EVENT_PASSENGER_REMOVED = 28`).
    pub fn on_passenger_boarded_like_cpp(
        &mut self,
        passenger: ObjectGuid,
        seat_id: i8,
        apply: bool,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
    ) -> Vec<SmartActionOutput> {
        let mut event_ctx = ctx.clone();
        event_ctx.invoker = Some(passenger);
        event_ctx.is_player_invoker = passenger.is_player();
        event_ctx.var0 = u32::from(seat_id as u8);
        event_ctx.var1 = 0;
        let event_type = if apply {
            SmartEventType::PassengerBoarded
        } else {
            SmartEventType::PassengerRemoved
        };
        self.process_events_for(event_type, &event_ctx, store)
    }
}
