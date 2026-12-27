//! Script hook registry surfaces ported from TrinityCore `ScriptMgr`.
//!
//! This crate intentionally starts small. It provides the common registration
//! and dispatch mechanics that content crates can use while the concrete script
//! families are ported incrementally from C++.

pub mod player {
    use wow_core::ObjectGuid;

    /// Stable represented identity passed to `PlayerScript::OnGiveXP` hooks.
    ///
    /// C++ passes mutable `Player*`/`Unit*` objects. The current Rust script
    /// boundary exposes their GUID identities and the mutable XP amount, which
    /// is sufficient for the bundled `xp_boost_PlayerScript`. Hooks that need
    /// richer Player/Unit state remain part of the wider PlayerScript port.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct GivePlayerXpContextLikeCpp {
        pub player_guid: ObjectGuid,
        /// `ObjectGuid::EMPTY` represents C++ `victim == nullptr`.
        pub victim_guid: ObjectGuid,
    }

    /// Registered `PlayerScript::OnGiveXP` callback.
    pub struct GivePlayerXpHookLikeCpp {
        pub name: &'static str,
        pub callback: fn(GivePlayerXpContextLikeCpp, &mut u32),
    }

    inventory::collect!(GivePlayerXpHookLikeCpp);

    /// Summary for one `ScriptMgr::OnGivePlayerXP` dispatch pass.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct GivePlayerXpDispatchSummaryLikeCpp {
        pub callbacks: usize,
    }

    /// Dispatch every registered callback over the same mutable amount, like
    /// C++ `FOREACH_SCRIPT(PlayerScript)->OnGiveXP(player, amount, victim)`.
    ///
    /// There is intentionally no registration-order contract here. Both C++
    /// references store code-only `PlayerScript` objects in an
    /// `unordered_multimap` and iterate that container directly
    /// (`ScriptMgr.cpp:1089-1100,1166-1186,1987-1990`); `inventory` likewise
    /// documents arbitrary iteration order. The current C++ trees contain one
    /// mutating `OnGiveXP` override (`xp_boost_PlayerScript`), so ordering is
    /// not observable. If another mutating override is ported, its C++ runtime
    /// order needs capture evidence rather than an invented name/loader sort.
    pub fn on_give_player_xp_like_cpp(
        context: GivePlayerXpContextLikeCpp,
        amount: &mut u32,
    ) -> GivePlayerXpDispatchSummaryLikeCpp {
        let mut callbacks = 0;
        for hook in inventory::iter::<GivePlayerXpHookLikeCpp> {
            let _name = hook.name;
            (hook.callback)(context, amount);
            callbacks += 1;
        }
        GivePlayerXpDispatchSummaryLikeCpp { callbacks }
    }
}

pub mod lifecycle {
    /// Lifecycle hook kind matching the worldserver-level `ScriptMgr` callbacks.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum LifecycleHookKindLikeCpp {
        Startup,
        Shutdown,
    }

    /// Summary for one lifecycle dispatch pass.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct LifecycleDispatchSummaryLikeCpp {
        pub hook: LifecycleHookKindLikeCpp,
        pub callbacks: usize,
    }

    /// Registered `sScriptMgr->OnStartup()` callback.
    ///
    /// C++ calls this after the realm is marked online and the freeze detector
    /// is armed. Rust keeps the same worldserver dispatch point and lets content
    /// crates register callbacks through `inventory::submit!`.
    pub struct StartupHookLikeCpp {
        pub name: &'static str,
        pub callback: fn(),
    }

    /// Registered `sScriptMgr->OnShutdown()` callback.
    ///
    /// C++ calls this during shutdown after network/threadpool teardown and
    /// before the realm is marked offline.
    pub struct ShutdownHookLikeCpp {
        pub name: &'static str,
        pub callback: fn(),
    }

    inventory::collect!(StartupHookLikeCpp);
    inventory::collect!(ShutdownHookLikeCpp);

    /// Dispatch all registered startup callbacks like `ScriptMgr::OnStartup`.
    pub fn on_startup_like_cpp() -> LifecycleDispatchSummaryLikeCpp {
        let mut callbacks = 0;
        for hook in inventory::iter::<StartupHookLikeCpp> {
            let _name = hook.name;
            (hook.callback)();
            callbacks += 1;
        }
        LifecycleDispatchSummaryLikeCpp {
            hook: LifecycleHookKindLikeCpp::Startup,
            callbacks,
        }
    }

    /// Dispatch all registered shutdown callbacks like `ScriptMgr::OnShutdown`.
    pub fn on_shutdown_like_cpp() -> LifecycleDispatchSummaryLikeCpp {
        let mut callbacks = 0;
        for hook in inventory::iter::<ShutdownHookLikeCpp> {
            let _name = hook.name;
            (hook.callback)();
            callbacks += 1;
        }
        LifecycleDispatchSummaryLikeCpp {
            hook: LifecycleHookKindLikeCpp::Shutdown,
            callbacks,
        }
    }
}

pub mod event {
    use std::sync::{LazyLock, RwLock};

    use wow_core::ObjectGuid;

    /// C++ `EventScript::OnTrigger(WorldObject* target, WorldObject* source, uint32 eventId)`
    /// (`ScriptMgr.h`, `GameEventSender.cpp:41`).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct EventTriggerContextLikeCpp<'a> {
        pub script_name: &'a str,
        pub event_id: u32,
        pub target_guid: Option<ObjectGuid>,
        pub source_guid: Option<ObjectGuid>,
        pub map_id: u16,
        pub instance_id: u32,
    }

    /// Registered `EventScript::OnTrigger` callback (`ScriptRegistry<EventScript>`).
    /// When `script_name` is non-empty, fires only for matching `event_script_names.ScriptName`;
    /// when `script_name` is empty, acts as a wildcard listener for all triggered events.
    #[derive(Clone, Copy)]
    pub struct EventTriggerHookLikeCpp {
        pub script_name: &'static str,
        pub callback: fn(EventTriggerContextLikeCpp<'_>),
    }

    static EVENT_TRIGGER_HOOKS_LIKE_CPP: LazyLock<RwLock<Vec<EventTriggerHookLikeCpp>>> =
        LazyLock::new(|| RwLock::new(Vec::new()));

    /// Register one `EventScript::OnTrigger` callback (`ScriptRegistry<EventScript>::AddScript`).
    /// Deduplicates by `(script_name, callback address)` so repeated init calls stay idempotent.
    pub fn register_event_trigger_hook_like_cpp(hook: EventTriggerHookLikeCpp) {
        if let Ok(mut guard) = EVENT_TRIGGER_HOOKS_LIKE_CPP.write()
            && !guard.iter().any(|existing| {
                existing.script_name == hook.script_name
                    && std::ptr::fn_addr_eq(existing.callback, hook.callback)
            })
        {
            guard.push(hook);
        }
    }

    /// Dispatch C++ `sScriptMgr->OnEventTrigger(target, source, eventId)`.
    /// Clones matching callbacks out of the read lock before invoking them so hooks never run
    /// under `EVENT_TRIGGER_HOOKS_LIKE_CPP`.
    #[must_use]
    pub fn on_event_trigger_like_cpp(context: EventTriggerContextLikeCpp<'_>) -> usize {
        let matching: Vec<fn(EventTriggerContextLikeCpp<'_>)> =
            match EVENT_TRIGGER_HOOKS_LIKE_CPP.read() {
                Ok(guard) => guard
                    .iter()
                    .filter(|hook| {
                        hook.script_name.is_empty()
                            || (!context.script_name.is_empty()
                                && hook.script_name == context.script_name)
                    })
                    .map(|hook| hook.callback)
                    .collect(),
                Err(_) => return 0,
            };
        for callback in &matching {
            callback(context);
        }
        matching.len()
    }
}

#[cfg(test)]
mod tests {
    use super::lifecycle::{
        LifecycleDispatchSummaryLikeCpp, LifecycleHookKindLikeCpp, ShutdownHookLikeCpp,
        StartupHookLikeCpp, on_shutdown_like_cpp, on_startup_like_cpp,
    };
    use super::player::{
        GivePlayerXpContextLikeCpp, GivePlayerXpHookLikeCpp, on_give_player_xp_like_cpp,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    use wow_core::ObjectGuid;

    static STARTUP_CALLS: AtomicUsize = AtomicUsize::new(0);
    static SHUTDOWN_CALLS: AtomicUsize = AtomicUsize::new(0);

    fn add_three_xp_like_cpp(context: GivePlayerXpContextLikeCpp, amount: &mut u32) {
        if context.player_guid == ObjectGuid::create_player(1, 101)
            && context.victim_guid == ObjectGuid::create_player(1, 202)
        {
            *amount += 3;
        }
    }

    fn add_seven_xp_like_cpp(context: GivePlayerXpContextLikeCpp, amount: &mut u32) {
        if context.player_guid == ObjectGuid::create_player(1, 101)
            && context.victim_guid == ObjectGuid::create_player(1, 202)
        {
            *amount += 7;
        }
    }

    fn record_startup_like_cpp() {
        STARTUP_CALLS.fetch_add(1, Ordering::SeqCst);
    }

    fn record_shutdown_like_cpp() {
        SHUTDOWN_CALLS.fetch_add(1, Ordering::SeqCst);
    }

    inventory::submit! {
        StartupHookLikeCpp {
            name: "test_startup_like_cpp",
            callback: record_startup_like_cpp,
        }
    }

    inventory::submit! {
        ShutdownHookLikeCpp {
            name: "test_shutdown_like_cpp",
            callback: record_shutdown_like_cpp,
        }
    }

    inventory::submit! {
        GivePlayerXpHookLikeCpp {
            name: "test_add_three_xp_like_cpp",
            callback: add_three_xp_like_cpp,
        }
    }

    inventory::submit! {
        GivePlayerXpHookLikeCpp {
            name: "test_add_seven_xp_like_cpp",
            callback: add_seven_xp_like_cpp,
        }
    }

    #[test]
    fn lifecycle_dispatch_runs_registered_callbacks_like_cpp() {
        let startup_before = STARTUP_CALLS.load(Ordering::SeqCst);
        let startup_summary = on_startup_like_cpp();
        assert_eq!(
            startup_summary,
            LifecycleDispatchSummaryLikeCpp {
                hook: LifecycleHookKindLikeCpp::Startup,
                callbacks: 1,
            }
        );
        assert_eq!(STARTUP_CALLS.load(Ordering::SeqCst), startup_before + 1);

        let shutdown_before = SHUTDOWN_CALLS.load(Ordering::SeqCst);
        let shutdown_summary = on_shutdown_like_cpp();
        assert_eq!(
            shutdown_summary,
            LifecycleDispatchSummaryLikeCpp {
                hook: LifecycleHookKindLikeCpp::Shutdown,
                callbacks: 1,
            }
        );
        assert_eq!(SHUTDOWN_CALLS.load(Ordering::SeqCst), shutdown_before + 1);
    }

    #[test]
    fn give_player_xp_dispatch_shares_mutable_amount_without_inventing_order() {
        let mut amount = 10;
        let summary = on_give_player_xp_like_cpp(
            GivePlayerXpContextLikeCpp {
                player_guid: ObjectGuid::create_player(1, 101),
                victim_guid: ObjectGuid::create_player(1, 202),
            },
            &mut amount,
        );

        assert_eq!(summary.callbacks, 2);
        assert_eq!(amount, 20);
    }

    static EVENT_TRIGGER_HITS: AtomicUsize = AtomicUsize::new(0);

    fn record_event_trigger_like_cpp(ctx: super::event::EventTriggerContextLikeCpp<'_>) {
        if ctx.event_id == 10286 {
            EVENT_TRIGGER_HITS.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn event_trigger_dispatch_matches_registered_script_name_like_cpp() {
        super::event::register_event_trigger_hook_like_cpp(super::event::EventTriggerHookLikeCpp {
            script_name: "event_test_p2_122",
            callback: record_event_trigger_like_cpp,
        });
        let before = EVENT_TRIGGER_HITS.load(Ordering::SeqCst);
        let hits =
            super::event::on_event_trigger_like_cpp(super::event::EventTriggerContextLikeCpp {
                script_name: "event_test_p2_122",
                event_id: 10286,
                target_guid: None,
                source_guid: Some(ObjectGuid::create_player(1, 55)),
                map_id: 533,
                instance_id: 7,
            });
        assert_eq!(hits, 1);
        assert_eq!(EVENT_TRIGGER_HITS.load(Ordering::SeqCst), before + 1);

        let misses =
            super::event::on_event_trigger_like_cpp(super::event::EventTriggerContextLikeCpp {
                script_name: "other_event_script",
                event_id: 10286,
                target_guid: None,
                source_guid: None,
                map_id: 533,
                instance_id: 7,
            });
        assert_eq!(misses, 0);
        assert_eq!(EVENT_TRIGGER_HITS.load(Ordering::SeqCst), before + 1);
    }
}
