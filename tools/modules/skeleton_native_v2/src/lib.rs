//! __MODULE_DISPLAY__ — a RustyCore Source API 2 native module.
//!
//! This is trusted in-process Rust code compiled into `world-modules` with full
//! privileges. Changing it requires sync, rebuild, and restart; there is no
//! native sandbox and no hot reload.

use std::sync::Arc;

use wow_module_api::{
    ModuleConfig, ModuleDescriptor, ModuleHooks, ModuleRegistrationError, ModuleRegistry,
    ModuleVersion, PlayerHook, PlayerLevelChangedSnapshot, PlayerLoginModule, PlayerLoginSnapshot,
    PlayerModule, ScopedEffects, XpGainSnapshot, XpPolicyContribution, XpPolicyModule,
};

/// Immutable validated settings resolved once at registration.
pub(crate) struct Module {
    enabled: bool,
    welcome_text: String,
    xp_percent: u32,
}

impl PlayerLoginModule for Module {
    fn on_player_login(&self, snapshot: &PlayerLoginSnapshot, effects: &mut ScopedEffects<'_>) {
        if self.enabled && snapshot.first_login {
            effects.send_system_message_self(self.welcome_text.clone());
        }
    }
}

impl PlayerModule for Module {
    fn enabled_hooks(&self) -> &'static [PlayerHook] {
        &[PlayerHook::LevelChanged]
    }

    fn on_level_changed(
        &self,
        snapshot: &PlayerLevelChangedSnapshot,
        effects: &mut ScopedEffects<'_>,
    ) {
        if self.enabled {
            effects.send_system_message_self(format!(
                "__MODULE_DISPLAY__: reached level {}!",
                snapshot.new_level
            ));
        }
    }
}

impl XpPolicyModule for Module {
    fn on_xp_gain(&self, _snapshot: &XpGainSnapshot) -> XpPolicyContribution {
        if !self.enabled || self.xp_percent == 100 {
            XpPolicyContribution::Pass
        } else {
            XpPolicyContribution::MultiplyPercent(self.xp_percent)
        }
    }
}

/// Registrar called by the generated compositor. Keep the name in sync with
/// `registrar` in `module.toml`.
pub fn register(
    registry: &mut ModuleRegistry,
    mut config: ModuleConfig,
) -> Result<(), ModuleRegistrationError> {
    let enabled = config.bool("enabled")?.unwrap_or(true);
    let welcome_text = config
        .text("welcome_text")?
        .ok_or_else(|| config.missing("welcome_text"))?;
    if welcome_text.trim().is_empty() {
        return Err(config.invalid("welcome_text", "must not be blank").into());
    }
    let xp_percent_raw = config.integer("xp_percent")?.unwrap_or(100);
    let xp_percent = u32::try_from(xp_percent_raw)
        .ok()
        .filter(|value| (1..=1000).contains(value))
        .ok_or_else(|| config.invalid("xp_percent", "must be between 1 and 1000"))?;
    // Any key the module did not read is an operator typo, not a silent no-op.
    config.finish()?;

    let descriptor = ModuleDescriptor::new(
        "__MODULE_ID__",
        ModuleVersion {
            major: 0,
            minor: 1,
            patch: 0,
        },
        "__MODULE_DISPLAY__",
    )?;
    let module = Arc::new(Module {
        enabled,
        welcome_text,
        xp_percent,
    });
    let hooks = ModuleHooks::new()
        .player_login(module.clone())
        .player(module.clone())
        .xp_policy(module);
    registry.register_module(descriptor, hooks)
}
