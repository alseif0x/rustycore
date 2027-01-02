// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use super::*;

#[derive(Default)]
struct WorldRecorder {
    seen: std::sync::Mutex<Vec<String>>,
}

impl WorldModule for WorldRecorder {
    fn on_config_loaded(&self, s: &ConfigLoadedSnapshot, e: &mut WorldEffects<'_>) {
        self.seen
            .lock()
            .unwrap()
            .push(format!("config {}", s.reload));
        e.log("configured");
    }
    fn on_startup(&self, s: &WorldStartupSnapshot, e: &mut WorldEffects<'_>) {
        self.seen
            .lock()
            .unwrap()
            .push(format!("startup {}", s.module_count));
        e.announce_world("The world is up.");
    }
    fn on_shutdown(&self, s: &WorldShutdownSnapshot, e: &mut WorldEffects<'_>) {
        self.seen
            .lock()
            .unwrap()
            .push(format!("shutdown {}", s.exit_code));
        e.log("bye");
    }
    fn on_update(&self, s: &WorldUpdateSnapshot, _e: &mut WorldEffects<'_>) {
        self.seen
            .lock()
            .unwrap()
            .push(format!("update {} {}", s.tick, s.diff_ms));
    }
}

fn world_registry(modules: &[(&str, std::sync::Arc<dyn WorldModule>)]) -> ModuleRegistry {
    let mut registry = ModuleRegistry::new();
    for (id, module) in modules {
        registry
            .register_module(
                ModuleDescriptor::new(id, version(), "World").expect("descriptor"),
                ModuleHooks::new().world(std::sync::Arc::clone(module)),
            )
            .expect("registration");
    }
    registry
}

#[test]
fn the_world_family_dispatches_each_hook_with_typed_world_effects() {
    let zulu = std::sync::Arc::new(WorldRecorder::default());
    let alpha = std::sync::Arc::new(WorldRecorder::default());
    let registry = world_registry(&[
        ("zulu.world", zulu.clone() as _),
        ("alpha.world", alpha.clone() as _),
    ]);
    assert!(registry.handles(HookFamily::World));
    assert!(!registry.handles(HookFamily::Player));

    let config = registry
        .dispatch_config_loaded(&ConfigLoadedSnapshot::new(false, 1, 80, 2))
        .effects
        .expect("valid");
    let seen: Vec<_> = config
        .iter()
        .map(|(m, e)| (m.as_str(), e.clone()))
        .collect();
    assert_eq!(
        seen,
        vec![
            (
                "alpha.world",
                WorldEffect::Log {
                    text: "configured".to_owned()
                }
            ),
            (
                "zulu.world",
                WorldEffect::Log {
                    text: "configured".to_owned()
                }
            ),
        ]
    );
    let startup = registry
        .dispatch_world_startup(&WorldStartupSnapshot::new("RustyCore", 1, 2))
        .effects
        .expect("valid");
    assert!(
        startup
            .iter()
            .all(|(_, e)| matches!(e, WorldEffect::AnnounceWorld { .. }))
    );
    assert!(
        registry
            .dispatch_world_update(&WorldUpdateSnapshot::new(50, 7))
            .effects
            .expect("valid")
            .is_empty()
    );
    let _ = registry.dispatch_world_shutdown(&WorldShutdownSnapshot::new(0));
    assert_eq!(
        *alpha.seen.lock().unwrap(),
        vec!["config false", "startup 2", "update 7 50", "shutdown 0"]
    );
}

#[test]
fn an_invalid_world_announcement_discards_only_the_offending_module() {
    struct Bad;
    impl WorldModule for Bad {
        fn on_startup(&self, _s: &WorldStartupSnapshot, e: &mut WorldEffects<'_>) {
            e.announce_world("x".repeat(300));
        }
    }
    let good = std::sync::Arc::new(WorldRecorder::default());
    let registry = world_registry(&[
        ("alpha.world", good as _),
        ("zulu.bad", std::sync::Arc::new(Bad) as _),
    ]);
    let outcome = registry.dispatch_world_startup(&WorldStartupSnapshot::new("RustyCore", 1, 2));
    assert_eq!(outcome.rejected.len(), 1);
    assert!(
        outcome.rejected[0].to_string().contains("zulu.bad"),
        "{}",
        outcome.rejected[0]
    );
    let effects = outcome
        .effects
        .expect("healthy sibling world effects must be preserved");
    let authors: Vec<_> = effects.iter().map(|(m, _)| m.as_str()).collect();
    assert_eq!(authors, vec!["alpha.world"]);
}

#[test]
fn a_panicking_world_update_disables_only_that_module() {
    struct Boom;
    impl WorldModule for Boom {
        fn on_update(&self, _s: &WorldUpdateSnapshot, _e: &mut WorldEffects<'_>) {
            panic!("tick bug");
        }
    }
    let good = std::sync::Arc::new(WorldRecorder::default());
    let registry = world_registry(&[
        ("alpha.world", good.clone() as _),
        ("mike.boom", std::sync::Arc::new(Boom) as _),
    ]);
    let first = registry.dispatch_world_update(&WorldUpdateSnapshot::new(50, 1));
    assert_eq!(first.disabled.len(), 1);
    let second = registry.dispatch_world_update(&WorldUpdateSnapshot::new(50, 2));
    assert!(second.disabled.is_empty());
    assert_eq!(
        *good.seen.lock().unwrap(),
        vec!["update 1 50", "update 2 50"]
    );
}

#[test]
fn the_timed_world_update_reports_each_module_callback_in_order() {
    struct Slow;
    impl WorldModule for Slow {
        fn on_update(&self, _s: &WorldUpdateSnapshot, _e: &mut WorldEffects<'_>) {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
    let quick = std::sync::Arc::new(WorldRecorder::default());
    let registry = world_registry(&[
        ("zulu.slow", std::sync::Arc::new(Slow) as _),
        ("alpha.quick", quick as _),
    ]);
    let (outcome, timings) = registry.dispatch_world_update_timed(&WorldUpdateSnapshot::new(50, 1));
    assert!(outcome.effects.expect("valid").is_empty());
    let ids: Vec<_> = timings.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, vec!["alpha.quick", "zulu.slow"]);
    assert!(timings[1].1 >= std::time::Duration::from_millis(2));
}

/// #1444 acceptance: the registry's share of the `world.update` tick cost
/// with zero modules and with one trivial module. Run in release with
/// `cargo test --release -p wow-module-api -- --ignored --nocapture
/// world_update_registry_cost`.
#[test]
#[ignore = "measurement, run explicitly"]
fn world_update_registry_cost_with_zero_and_one_trivial_module() {
    struct Trivial;
    impl WorldModule for Trivial {}
    const TICKS: u64 = 1_000_000;
    let measure = |registry: &ModuleRegistry| {
        let start = std::time::Instant::now();
        for tick in 1..=TICKS {
            if registry.handles(HookFamily::World) {
                let _ = std::hint::black_box(
                    registry.dispatch_world_update_timed(&WorldUpdateSnapshot::new(10, tick)),
                );
            }
        }
        start.elapsed().as_nanos() as f64 / TICKS as f64
    };
    let zero = ModuleRegistry::new();
    let one = world_registry(&[("trivial.world", std::sync::Arc::new(Trivial) as _)]);
    let zero_ns = measure(&zero);
    let one_ns = measure(&one);
    println!(
        "world.update registry cost ({}): zero modules {zero_ns:.1} ns/tick, one trivial module {one_ns:.1} ns/tick, over {TICKS} ticks",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );
    assert!(zero_ns < one_ns);
}

// ── `player.creature_kill` and `player.spell_cast` (#1444 H3) ─────────────

#[derive(Default)]
struct CombatRecorder {
    seen: std::sync::Mutex<Vec<String>>,
}

impl PlayerModule for CombatRecorder {
    fn on_creature_kill(&self, s: &CreatureKillSnapshot, e: &mut ScopedEffects<'_>) {
        self.seen.lock().unwrap().push(format!(
            "kill {} lvl {} map {}",
            s.creature_entry, s.creature_level, s.map_id
        ));
        e.send_system_message_self("kill");
    }
    fn on_spell_cast(&self, s: &SpellCastSnapshot, _e: &mut ScopedEffects<'_>) {
        self.seen
            .lock()
            .unwrap()
            .push(format!("cast {} triggered {}", s.spell_id, s.triggered));
    }
}

#[test]
fn creature_kill_and_spell_cast_dispatch_through_the_player_family() {
    let recorder = std::sync::Arc::new(CombatRecorder::default());
    let mut registry = ModuleRegistry::new();
    registry
        .register_module(
            ModuleDescriptor::new("alpha.combat", version(), "Combat").unwrap(),
            ModuleHooks::new().player(recorder.clone()),
        )
        .unwrap();
    let player = ObjectGuid::create_player(1, 42);
    let kill = registry
        .dispatch_creature_kill(&CreatureKillSnapshot::new(
            player,
            ObjectGuid::EMPTY,
            299,
            5,
            0,
        ))
        .effects
        .expect("valid");
    assert_eq!(kill.len(), 1);
    assert!(
        registry
            .dispatch_spell_cast(&SpellCastSnapshot::new(
                player,
                133,
                ObjectGuid::EMPTY,
                ObjectGuid::EMPTY,
                false,
            ))
            .effects
            .expect("valid")
            .is_empty()
    );
    assert_eq!(
        *recorder.seen.lock().unwrap(),
        vec!["kill 299 lvl 5 map 0", "cast 133 triggered false"]
    );
}

#[test]
fn creature_kill_and_spell_cast_default_to_no_effect() {
    struct Silent;
    impl PlayerModule for Silent {}
    let mut registry = ModuleRegistry::new();
    registry
        .register_module(
            ModuleDescriptor::new("alpha.silent", version(), "Silent").unwrap(),
            ModuleHooks::new().player(std::sync::Arc::new(Silent)),
        )
        .unwrap();
    let player = ObjectGuid::create_player(1, 42);
    assert!(
        registry
            .dispatch_creature_kill(&CreatureKillSnapshot::new(player, player, 1, 1, 0))
            .effects
            .expect("valid")
            .is_empty()
    );
}

// ── `item.equipped`, `player.loot_item`, `player.loot_money` (#1444 H4) ──

#[derive(Default)]
struct ItemRecorder {
    seen: std::sync::Mutex<Vec<String>>,
}

impl PlayerModule for ItemRecorder {
    fn on_equip(&self, s: &ItemEquippedSnapshot, e: &mut ScopedEffects<'_>) {
        self.seen
            .lock()
            .unwrap()
            .push(format!("equip {} {} {}", s.item_entry, s.bag, s.slot));
        e.send_system_message_self("equipped");
    }
    fn on_loot_item(&self, s: &LootItemSnapshot, e: &mut ScopedEffects<'_>) {
        self.seen
            .lock()
            .unwrap()
            .push(format!("loot {} x{}", s.item_id, s.count));
        e.send_system_message_self("looted");
    }
    fn on_loot_money(&self, s: &LootMoneySnapshot, _e: &mut ScopedEffects<'_>) {
        self.seen
            .lock()
            .unwrap()
            .push(format!("money {} {}", s.money, s.share));
    }
}

#[test]
fn equip_and_loot_hooks_dispatch_through_the_player_family() {
    let recorder = std::sync::Arc::new(ItemRecorder::default());
    let mut registry = ModuleRegistry::new();
    registry
        .register_module(
            ModuleDescriptor::new("alpha.items", version(), "Items").unwrap(),
            ModuleHooks::new().player(recorder.clone()),
        )
        .unwrap();
    let player = ObjectGuid::create_player(1, 42);
    let item = ObjectGuid::create_item(1, 7);
    let creature =
        ObjectGuid::create_world_object(wow_core::guid::HighGuid::Creature, 0, 1, 0, 0, 6, 9);
    let equip = registry
        .dispatch_item_equipped(&ItemEquippedSnapshot::new(player, item, 25, 255, 15))
        .effects
        .expect("valid");
    assert_eq!(equip.len(), 1);
    let loot = registry
        .dispatch_loot_item(&LootItemSnapshot::new(player, 2589, 3, creature))
        .effects
        .expect("valid");
    assert_eq!(loot.len(), 1);
    assert!(
        registry
            .dispatch_loot_money(&LootMoneySnapshot::new(player, creature, 90, 30))
            .effects
            .expect("valid")
            .is_empty()
    );
    assert_eq!(
        *recorder.seen.lock().unwrap(),
        vec!["equip 25 255 15", "loot 2589 x3", "money 90 30"]
    );
    assert!(!registry.handles(HookFamily::Chat));
}

// ── `chat.message`, a pre-decision (#1444 H4) ────────────────────────────

struct Chat(fn(&ChatMessageSnapshot) -> ChatDecision);

impl ChatModule for Chat {
    fn on_chat_message(&self, snapshot: &ChatMessageSnapshot) -> ChatDecision {
        (self.0)(snapshot)
    }
}

fn chat_registry(modules: &[(&str, fn(&ChatMessageSnapshot) -> ChatDecision)]) -> ModuleRegistry {
    let mut registry = ModuleRegistry::new();
    for (id, decide) in modules {
        registry
            .register_module(
                ModuleDescriptor::new(id, version(), "Chat").unwrap(),
                ModuleHooks::new().chat(std::sync::Arc::new(Chat(*decide))),
            )
            .unwrap();
    }
    registry
}

fn say(text: &str) -> ChatMessageSnapshot {
    ChatMessageSnapshot::new(
        ObjectGuid::create_player(1, 42),
        ChatKind::Say,
        7,
        text,
        None,
    )
}

#[test]
fn chat_replacements_chain_in_module_id_order() {
    // Registered out of order: `ModuleId` order decides, not registration.
    let registry = chat_registry(&[
        ("zulu.shout", |s| {
            ChatDecision::ReplaceText(s.text.to_uppercase())
        }),
        ("alpha.censor", |s| {
            ChatDecision::ReplaceText(s.text.replace("darn", "****"))
        }),
    ]);
    assert!(registry.handles(HookFamily::Chat));
    assert!(!registry.handles(HookFamily::Player));
    let outcome = registry.dispatch_chat_message(&say("darn it"));
    assert_eq!(
        outcome.decision,
        ChatDecision::ReplaceText("**** IT".to_owned())
    );
    assert_eq!(outcome.denied_by, None);
}

#[test]
fn the_first_chat_deny_wins_and_stops_the_dispatch() {
    let registry = chat_registry(&[
        ("alpha.block", |s| {
            if s.text.contains("gold") {
                ChatDecision::Deny
            } else {
                ChatDecision::Allow
            }
        }),
        ("zulu.boom", |_| panic!("must not run after a deny")),
    ]);
    let denied = registry.dispatch_chat_message(&say("cheap gold here"));
    assert_eq!(denied.decision, ChatDecision::Deny);
    assert_eq!(
        denied.denied_by.as_ref().map(ModuleId::as_str),
        Some("alpha.block")
    );
    assert!(
        denied.disabled.is_empty(),
        "the module after the deny never ran"
    );
}

#[test]
fn an_unchanged_chat_message_is_allowed() {
    let registry = chat_registry(&[("alpha.quiet", |_| ChatDecision::Allow)]);
    assert_eq!(
        registry.dispatch_chat_message(&say("hello")).decision,
        ChatDecision::Allow
    );
    assert_eq!(
        ModuleRegistry::new()
            .dispatch_chat_message(&say("hello"))
            .decision,
        ChatDecision::Allow
    );
}

#[test]
fn a_panicking_chat_module_is_disabled_and_its_decision_discarded() {
    let registry = chat_registry(&[
        ("alpha.boom", |_| panic!("chat bug")),
        ("zulu.tag", |s| {
            ChatDecision::ReplaceText(format!("{} (ok)", s.text))
        }),
    ]);
    let first = registry.dispatch_chat_message(&say("hi"));
    assert_eq!(
        first.decision,
        ChatDecision::ReplaceText("hi (ok)".to_owned())
    );
    assert_eq!(first.disabled.len(), 1);
    assert!(registry.is_disabled(&ModuleId::new("alpha.boom").unwrap()));
    let second = registry.dispatch_chat_message(&say("hi"));
    assert!(second.disabled.is_empty());
}

// ── Per-hook interest (#1444 H4, AzerothCore `CALL_ENABLED_HOOKS`) ────────

struct KillsOnly {
    seen: std::sync::Mutex<Vec<&'static str>>,
}

impl PlayerModule for KillsOnly {
    fn enabled_hooks(&self) -> &'static [PlayerHook] {
        &[PlayerHook::CreatureKill]
    }
    fn on_creature_kill(&self, _s: &CreatureKillSnapshot, _e: &mut ScopedEffects<'_>) {
        self.seen.lock().unwrap().push("kill");
    }
    fn on_spell_cast(&self, _s: &SpellCastSnapshot, _e: &mut ScopedEffects<'_>) {
        self.seen.lock().unwrap().push("cast");
    }
}

#[test]
fn the_player_interest_query_and_dispatch_follow_the_enabled_hooks() {
    let module = std::sync::Arc::new(KillsOnly {
        seen: std::sync::Mutex::new(Vec::new()),
    });
    let mut registry = ModuleRegistry::new();
    registry
        .register_module(
            ModuleDescriptor::new("alpha.kills", version(), "Kills").unwrap(),
            ModuleHooks::new().player(module.clone()),
        )
        .unwrap();
    assert!(registry.handles(HookFamily::Player));
    assert!(registry.handles_player_hook(PlayerHook::CreatureKill));
    assert!(!registry.handles_player_hook(PlayerHook::SpellCast));
    assert!(!registry.handles_player_hook(PlayerHook::LootMoney));

    let player = ObjectGuid::create_player(1, 42);
    let _ = registry.dispatch_spell_cast(&SpellCastSnapshot::new(
        player,
        133,
        ObjectGuid::EMPTY,
        ObjectGuid::EMPTY,
        false,
    ));
    let _ = registry.dispatch_creature_kill(&CreatureKillSnapshot::new(
        player,
        ObjectGuid::EMPTY,
        299,
        5,
        0,
    ));
    assert_eq!(
        *module.seen.lock().unwrap(),
        vec!["kill"],
        "a hook the module did not enable is never called"
    );
}

#[test]
fn an_undeclared_player_module_enables_every_hook() {
    struct Undeclared;
    impl PlayerModule for Undeclared {}
    let mut registry = ModuleRegistry::new();
    registry
        .register_module(
            ModuleDescriptor::new("alpha.all", version(), "All").unwrap(),
            ModuleHooks::new().player(std::sync::Arc::new(Undeclared)),
        )
        .unwrap();
    for hook in PlayerHook::ALL {
        assert!(registry.handles_player_hook(*hook), "{hook:?}");
    }
}

// ── The `creature.*` family (#1444 H3b) ──────────────────────────────────

#[derive(Default)]
struct CreatureRecorder {
    seen: std::sync::Mutex<Vec<String>>,
}

impl CreatureModule for CreatureRecorder {
    fn on_added_to_world(&self, s: &CreatureAddedToWorldSnapshot, e: &mut WorldEffects<'_>) {
        self.seen
            .lock()
            .unwrap()
            .push(format!("added {} map {}", s.entry, s.location.map_id));
        e.log("added");
    }
    fn on_died(&self, s: &CreatureDiedSnapshot, e: &mut WorldEffects<'_>) {
        self.seen
            .lock()
            .unwrap()
            .push(format!("died {} map {}", s.entry, s.location.map_id));
        e.announce_world("A creature died.");
    }
}

#[test]
fn the_creature_family_dispatches_with_world_effects() {
    let recorder = std::sync::Arc::new(CreatureRecorder::default());
    let mut registry = ModuleRegistry::new();
    assert!(!registry.handles(HookFamily::Creature));
    registry
        .register_module(
            ModuleDescriptor::new("alpha.creatures", version(), "Creatures").unwrap(),
            ModuleHooks::new().creature(recorder.clone()),
        )
        .unwrap();
    assert!(registry.handles(HookFamily::Creature));
    assert!(!registry.handles(HookFamily::World));
    let guid = ObjectGuid::EMPTY;
    let location = CreatureLocation::new(571, 0, 1.0, 2.0, 3.0, 0.5);
    let added = registry
        .dispatch_creature_added_to_world(&CreatureAddedToWorldSnapshot::new(guid, 299, location))
        .effects
        .expect("valid");
    assert_eq!(added.len(), 1);
    let died = registry
        .dispatch_creature_died(&CreatureDiedSnapshot::new(guid, 299, location))
        .effects
        .expect("valid");
    assert_eq!(died.len(), 1);
    assert_eq!(
        *recorder.seen.lock().unwrap(),
        vec!["added 299 map 571", "died 299 map 571"]
    );
}

#[test]
fn a_panicking_creature_module_is_disabled() {
    struct Panics;
    impl CreatureModule for Panics {
        fn on_died(&self, _s: &CreatureDiedSnapshot, _e: &mut WorldEffects<'_>) {
            panic!("boom");
        }
    }
    let mut registry = ModuleRegistry::new();
    registry
        .register_module(
            ModuleDescriptor::new("alpha.panics", version(), "Panics").unwrap(),
            ModuleHooks::new().creature(std::sync::Arc::new(Panics)),
        )
        .unwrap();
    let location = CreatureLocation::new(0, 0, 0.0, 0.0, 0.0, 0.0);
    let outcome =
        registry.dispatch_creature_died(&CreatureDiedSnapshot::new(ObjectGuid::EMPTY, 1, location));
    assert_eq!(outcome.disabled.len(), 1);
    assert!(!registry.handles(HookFamily::Creature));
}
