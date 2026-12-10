// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Host-side policy adapters bridging `wow-module-api` pre-decision hooks into
//! `wow-world` domain ports (#583 M1).

use tracing::{debug, warn};
use wow_module_api::{ModuleRegistry, XpGainSnapshot, XpGainSource};
use wow_world_quest::{XpPolicyGainSourceLikeCpp, XpPolicyHookEventLikeCpp};

/// Dispatch `HookFamily::XpPolicy` for `event` through `registry`.
///
/// Fails closed to `event.base_xp` on runtime exclusive-override conflict and
/// logs any module disabled by a panic.
pub(crate) fn resolve_xp_gain_policy_like_cpp(
    registry: &ModuleRegistry,
    event: &XpPolicyHookEventLikeCpp,
) -> u32 {
    let source = match event.source {
        XpPolicyGainSourceLikeCpp::Kill => XpGainSource::Kill,
        XpPolicyGainSourceLikeCpp::Quest => XpGainSource::Quest,
        XpPolicyGainSourceLikeCpp::Exploration => XpGainSource::Exploration,
        XpPolicyGainSourceLikeCpp::Other => XpGainSource::Other,
    };
    let snapshot = XpGainSnapshot {
        player_guid: event.guid,
        level: event.level,
        base_xp: event.base_xp,
        source,
    };
    match registry.dispatch_xp_gain_policy(&snapshot) {
        Ok(resolution) => {
            for module in &resolution.disabled {
                warn!(
                    %module,
                    hook = "xp.policy",
                    "linked module panicked; disabled for the rest of the process"
                );
            }
            if resolution.final_xp != event.base_xp {
                debug!(
                    base_xp = event.base_xp,
                    final_xp = resolution.final_xp,
                    contributors = resolution.trace.len(),
                    "xp.policy adjusted XP gain"
                );
            }
            resolution.final_xp
        }
        Err(conflict) => {
            warn!(
                %conflict,
                base_xp = event.base_xp,
                "xp.policy exclusive override conflict; falling back to base XP"
            );
            event.base_xp
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use wow_core::ObjectGuid;
    use wow_module_api::{
        HookFamily, ModuleDescriptor, ModuleHooks, ModuleId, ModuleRegistry, ModuleVersion,
        XpGainSnapshot, XpGainSource, XpPolicyContribution, XpPolicyModule,
    };
    use wow_world_quest::{XpPolicyGainSourceLikeCpp, XpPolicyHookEventLikeCpp};

    use super::resolve_xp_gain_policy_like_cpp;

    fn descriptor(id: &str) -> ModuleDescriptor {
        ModuleDescriptor::new(
            id,
            ModuleVersion {
                major: 1,
                minor: 0,
                patch: 0,
            },
            id,
        )
        .expect("valid descriptor")
    }

    struct StaticPolicy {
        contribution: XpPolicyContribution,
        expected_source: Option<XpGainSource>,
    }

    impl XpPolicyModule for StaticPolicy {
        fn on_xp_gain(&self, snapshot: &XpGainSnapshot) -> XpPolicyContribution {
            if let Some(expected) = self.expected_source {
                assert_eq!(snapshot.source, expected);
            }
            self.contribution
        }
    }

    struct PanickingPolicy;

    impl XpPolicyModule for PanickingPolicy {
        fn on_xp_gain(&self, _snapshot: &XpGainSnapshot) -> XpPolicyContribution {
            panic!("intentional test panic");
        }
    }

    #[test]
    fn resolves_ordered_contributions_and_isolates_panic() {
        let mut registry = ModuleRegistry::new();
        registry
            .register_module(
                descriptor("mod.b_flat"),
                ModuleHooks::new().xp_policy(Arc::new(StaticPolicy {
                    contribution: XpPolicyContribution::FlatBonus(25),
                    expected_source: Some(XpGainSource::Quest),
                })),
            )
            .unwrap();
        registry
            .register_module(
                descriptor("mod.a_double"),
                ModuleHooks::new().xp_policy(Arc::new(StaticPolicy {
                    contribution: XpPolicyContribution::MultiplyPercent(200),
                    expected_source: Some(XpGainSource::Quest),
                })),
            )
            .unwrap();
        registry
            .register_module(
                descriptor("mod.c_panic"),
                ModuleHooks::new().xp_policy(Arc::new(PanickingPolicy)),
            )
            .unwrap();

        assert!(registry.handles(HookFamily::XpPolicy));
        let event = XpPolicyHookEventLikeCpp {
            guid: ObjectGuid::create_player(1, 7),
            level: 20,
            base_xp: 100,
            source: XpPolicyGainSourceLikeCpp::Quest,
        };
        assert_eq!(resolve_xp_gain_policy_like_cpp(&registry, &event), 225);
        assert!(registry.is_disabled(&ModuleId::new("mod.c_panic").unwrap()));
    }

    #[test]
    fn fails_closed_to_base_xp_on_exclusive_override_conflict() {
        let mut registry = ModuleRegistry::new();
        registry
            .register_module(
                descriptor("mod.one"),
                ModuleHooks::new().xp_policy(Arc::new(StaticPolicy {
                    contribution: XpPolicyContribution::ExclusiveOverride(999),
                    expected_source: Some(XpGainSource::Kill),
                })),
            )
            .unwrap();
        registry
            .register_module(
                descriptor("mod.two"),
                ModuleHooks::new().xp_policy(Arc::new(StaticPolicy {
                    contribution: XpPolicyContribution::ExclusiveOverride(111),
                    expected_source: Some(XpGainSource::Kill),
                })),
            )
            .unwrap();

        let event = XpPolicyHookEventLikeCpp {
            guid: ObjectGuid::create_player(1, 8),
            level: 30,
            base_xp: 150,
            source: XpPolicyGainSourceLikeCpp::Kill,
        };
        assert_eq!(resolve_xp_gain_policy_like_cpp(&registry, &event), 150);
    }

    #[test]
    fn session_module_hooks_port_enforces_zero_module_fast_path_and_ordered_xp_policy() {
        use crate::session::SessionModuleHooksLikeCpp;
        use wow_world_quest::QuestModuleHookPortLikeCpp;

        // Zero-module registry: interest query returns false (zero allocation fast path).
        let plain = SessionModuleHooksLikeCpp::default();
        assert!(!plain.xp_policy_hook_wanted_like_cpp());

        // Installed registry: interest query returns true and dispatches in ModuleId order.
        let mut registry = ModuleRegistry::new();
        registry
            .register_module(
                descriptor("mod.b_flat"),
                ModuleHooks::new().xp_policy(Arc::new(StaticPolicy {
                    contribution: XpPolicyContribution::FlatBonus(25),
                    expected_source: Some(XpGainSource::Other),
                })),
            )
            .unwrap();
        registry
            .register_module(
                descriptor("mod.a_double"),
                ModuleHooks::new().xp_policy(Arc::new(StaticPolicy {
                    contribution: XpPolicyContribution::MultiplyPercent(200),
                    expected_source: Some(XpGainSource::Other),
                })),
            )
            .unwrap();

        let mut hooks = SessionModuleHooksLikeCpp::default();
        assert!(hooks.install_like_cpp(Arc::new(registry)));
        assert!(hooks.xp_policy_hook_wanted_like_cpp());
        let event = XpPolicyHookEventLikeCpp {
            guid: ObjectGuid::create_player(1, 902),
            level: 10,
            base_xp: 50,
            source: XpPolicyGainSourceLikeCpp::Other,
        };
        assert_eq!(hooks.resolve_xp_gain_policy_like_cpp(&event), 125);
    }
}
