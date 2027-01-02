//! CLI, configuration resolution, and startup policy.

use super::super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WorldServerCliLikeCpp {
    pub(crate) config_file: Option<PathBuf>,
    pub(crate) config_dir: PathBuf,
    pub(crate) show_version: bool,
    pub(crate) show_help: bool,
}

impl WorldServerCliLikeCpp {
    pub(crate) fn parse_from(args: impl IntoIterator<Item = String>) -> Self {
        let mut cli = Self::default();
        let mut args = args.into_iter();

        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--help" | "-h" => cli.show_help = true,
                "--version" | "-v" => cli.show_version = true,
                "--config" | "-c" => {
                    if let Some(value) = args.next() {
                        cli.config_file = Some(PathBuf::from(value));
                    }
                }
                "--config-dir" | "-cd" => {
                    if let Some(value) = args.next() {
                        cli.config_dir = PathBuf::from(value);
                    }
                }
                _ => {
                    if let Some(value) = arg.strip_prefix("--config=") {
                        cli.config_file = Some(PathBuf::from(value));
                    } else if let Some(value) = arg.strip_prefix("--config-dir=") {
                        cli.config_dir = PathBuf::from(value);
                    }
                }
            }
        }

        cli
    }
}

impl Default for WorldServerCliLikeCpp {
    fn default() -> Self {
        Self {
            config_file: None,
            config_dir: PathBuf::from(WORLD_CONFIG_DIR),
            show_version: false,
            show_help: false,
        }
    }
}

pub(crate) fn worldserver_cli_help_like_cpp() -> &'static str {
    "Allowed options:\n  -h [ --help ]                  print usage message\n  -v [ --version ]               print version build info\n  -c [ --config ] <arg>          use <arg> as configuration file\n  -cd [ --config-dir ] <arg>     use <arg> as directory with additional config files\n"
}

pub(crate) fn worldserver_full_version_like_cpp() -> String {
    let revision = worldserver_revision_like_cpp();
    format!(
        "RustyCore World Server {} (rev {revision})",
        env!("CARGO_PKG_VERSION")
    )
}

pub(crate) fn worldserver_revision_like_cpp() -> &'static str {
    option_env!("GIT_HASH")
        .or(option_env!("VERGEN_GIT_SHA"))
        .unwrap_or("unknown")
}

pub(crate) fn load_world_config(cli: &WorldServerCliLikeCpp) -> Result<LoadReport> {
    let config_dir = cli.config_dir.to_string_lossy();
    if let Some(config_file) = &cli.config_file {
        let config_file = config_file.to_string_lossy();
        return load_world_config_from(&[config_file.as_ref()], config_dir.as_ref());
    }

    load_world_config_from(WORLD_CONFIG_CANDIDATES, config_dir.as_ref())
}

pub(crate) fn load_world_config_from(
    config_candidates: &[&str],
    config_dir: &str,
) -> Result<LoadReport> {
    let loaded_config = wow_config::load_config_with_fallbacks(config_candidates, config_dir)
        .context("Failed to load worldserver.conf")?;

    if loaded_config.candidate_index > 1 {
        tracing::warn!(
            config = %loaded_config.initial_file,
            "Using legacy Rust config filename; prefer worldserver.conf"
        );
    }

    Ok(loaded_config)
}

pub(crate) fn log_database_target_like_cpp(kind: &str, info: &DatabaseInfo) {
    info!(
        database_kind = kind,
        host = %info.host,
        port_or_socket = %info.port_or_socket,
        database = %info.database,
        "Connecting to database"
    );
}

pub(crate) fn log_startup_banner_like_cpp(config_report: &LoadReport) {
    info!("{}", worldserver_full_version_like_cpp());
    info!(
        config = %config_report.initial_file,
        "Using configuration file"
    );
    for loaded_file in &config_report.loaded_files {
        info!(config = %loaded_file, "Using additional configuration file");
    }
    for overridden_key in &config_report.overridden_keys {
        info!(
            key = %overridden_key,
            "Configuration field was overridden with environment variable"
        );
    }
    info!(
        tls_backend = "rustls",
        rustls = "0.23",
        tokio_rustls = "0.26",
        sqlx = "0.8",
        "Using Rust dependency versions"
    );
}

pub(crate) fn database_pool_size_like_cpp(name: &str) -> u32 {
    let worker_threads =
        database_thread_count_like_cpp(&format!("{name}Database.WorkerThreads"), 1);
    let synch_threads = database_thread_count_like_cpp(&format!("{name}Database.SynchThreads"), 1);
    let configured = worker_threads + synch_threads;
    if name == "Character" {
        configured.saturating_add(2).max(4)
    } else {
        configured
    }
}

pub(crate) fn database_thread_count_like_cpp(key: &str, default: u32) -> u32 {
    let value = wow_config::get_value_default::<u32>(key, default);
    if !(1..=32).contains(&value) {
        warn!("{key}={value} is outside 1..32; using {default}");
        return default;
    }
    value
}

/// Warn about the retired creature tick owner keys.
///
/// #1263 F6-8D3b-2: production has a single creature runtime, the canonical
/// map update loop, which runs every creature phase on the canonical
/// incarnations (C++ `Map::Update` → `Creature::Update`). #1263 F6-8E deleted
/// the legacy global creature loop and the per-session tick together with the
/// owner value that selected them. The two former selection keys are retired
/// and ignored, with a startup warning when a configuration still sets them:
/// `RustyCore.LegacyCreatureGlobalRuntime` and `RustyCore.CanonicalCreatureRuntime`.
pub(crate) fn warn_retired_creature_tick_owner_keys_like_cpp() {
    for key in [
        RUSTYCORE_LEGACY_CREATURE_GLOBAL_RUNTIME_CONFIG,
        RUSTYCORE_CANONICAL_CREATURE_RUNTIME_CONFIG,
    ] {
        if wow_config::get_value::<u8>(key).is_some() {
            warn!(
                key,
                "Retired creature tick owner key ignored: the canonical map loop is the only creature runtime"
            );
        }
    }
}

pub(crate) fn realm_id_like_cpp() -> Result<u16> {
    let Some(realm_id) = wow_config::get_value::<u16>("RealmID") else {
        bail!("Realm ID not defined in configuration file");
    };
    if realm_id == 0 {
        bail!("Realm ID not defined in configuration file");
    }
    Ok(realm_id)
}

pub(crate) fn world_config_u16(configs: &WorldConfigSet, enum_name: &str, default: u16) -> u16 {
    configs
        .get_int(enum_name)
        .map(|value| value as u16)
        .unwrap_or(default)
}

pub(crate) fn world_config_u8(configs: &WorldConfigSet, enum_name: &str, default: u8) -> u8 {
    configs
        .get_int(enum_name)
        .map(|value| value as u8)
        .unwrap_or(default)
}

pub(crate) fn max_primary_trade_skills_like_cpp(configs: &WorldConfigSet) -> u8 {
    configs
        .get_int("CONFIG_MAX_PRIMARY_TRADE_SKILL")
        .filter(|configured| {
            *configured <= u32::from(wow_config::MAX_PRIMARY_TRADE_SKILLS_CONFIG_LIKE_CPP)
        })
        .and_then(|configured| u8::try_from(configured).ok())
        .unwrap_or(wow_config::DEFAULT_MAX_PRIMARY_TRADE_SKILLS_LIKE_CPP)
}

pub(crate) fn world_config_u32(configs: &WorldConfigSet, enum_name: &str, default: u32) -> u32 {
    configs
        .get_int(enum_name)
        .and_then(|value| u32::try_from(value).ok())
        .unwrap_or(default)
}

pub(crate) fn world_config_f32(configs: &WorldConfigSet, enum_name: &str, default: f32) -> f32 {
    configs.get_float(enum_name).unwrap_or(default)
}

pub(crate) fn world_config_bool(configs: &WorldConfigSet, enum_name: &str, default: bool) -> bool {
    configs.get_bool(enum_name).unwrap_or(default)
}

/// Resolve only the keep-abandoned facts proven by Source cleaner policy.
/// `None` means the enabled cleaner may retain QUESTSTATUS, whose current
/// persistent world-variable flags have no Rust owner yet.
pub(crate) fn quest_status_keep_abandoned_like_cpp(configs: &WorldConfigSet) -> Option<bool> {
    const CLEANING_FLAG_QUESTSTATUS_LIKE_CPP: u32 = 0x10;

    let cleaner_enabled = world_config_bool(configs, "CONFIG_CLEAN_CHARACTER_DB", false);
    let persistent_flags = world_config_u32(configs, "CONFIG_PERSISTENT_CHARACTER_CLEAN_FLAGS", 0);
    (!cleaner_enabled || persistent_flags & CLEANING_FLAG_QUESTSTATUS_LIKE_CPP == 0).then_some(true)
}

pub(crate) fn declined_names_used_for_realm_category_like_cpp(
    configured: bool,
    realm_zone: u32,
    categories: &wow_data::CfgCategoriesStore,
) -> bool {
    configured
        || categories.get(realm_zone).is_some_and(|category| {
            category.create_charset_mask & CFG_CATEGORIES_CHARSET_RUSSIAN_LIKE_CPP != 0
        })
}

/// Mirrors C++ `World::LoadConfigSettings`: Russian realm categories always
/// enable declined names, regardless of the explicit `DeclinedNames` value.
pub(crate) fn declined_names_used_like_cpp(
    configs: &WorldConfigSet,
    categories: &wow_data::CfgCategoriesStore,
) -> bool {
    declined_names_used_for_realm_category_like_cpp(
        world_config_bool(configs, "CONFIG_DECLINED_NAMES_USED", false),
        world_config_u32(
            configs,
            "CONFIG_REALM_ZONE",
            HARDCODED_DEVELOPMENT_REALM_CATEGORY_ID_LIKE_CPP,
        ),
        categories,
    )
}

#[cfg(test)]
pub(crate) fn min_world_update_time_ms_like_cpp() -> u32 {
    wow_config::get_value_default("MinWorldUpdateTime", 1_u32)
}

#[cfg(test)]
pub(crate) fn max_core_stuck_time_secs_like_cpp() -> u32 {
    wow_config::get_value_default("MaxCoreStuckTime", 60_u32)
}

#[cfg(test)]
pub(crate) fn max_core_stuck_time_ms_like_cpp() -> u32 {
    max_core_stuck_time_secs_like_cpp().wrapping_mul(1_000)
}

pub(crate) fn max_skill_value_like_cpp(configs: &WorldConfigSet) -> u32 {
    let max_player_level = u32::from(world_config_u8(configs, "CONFIG_MAX_PLAYER_LEVEL", 80));
    if max_player_level > 60 {
        300 + ((max_player_level - 60) * 75) / 10
    } else {
        max_player_level * 5
    }
}

pub(crate) fn mmap_runtime_config_like_cpp(
    configs: &WorldConfigSet,
    disabled_map_ids: HashSet<u32>,
) -> MMapRuntimeConfigLikeCpp {
    MMapRuntimeConfigLikeCpp {
        data_dir: wow_config::get_string_default("DataDir", "./Data"),
        enabled: world_config_bool(configs, "CONFIG_ENABLE_MMAPS", true),
        disabled_map_ids,
    }
}

pub(crate) async fn load_disable_mgr_like_cpp(
    persistence: &dyn wow_persistence::ConditionDisableCatalogPersistencePortLikeCpp,
    map_store: &wow_data::MapStore,
    map_difficulty_store: &wow_data::MapDifficultyStore,
    spell_store: &wow_data::SpellStore,
    quest_store: &wow_data::quest::QuestStore,
    criteria_store: &wow_data::Db2IdStore,
    battlemaster_list_store: &wow_data::Db2IdStore,
) -> Result<wow_data::DisableMgrLikeCpp> {
    let disable_mgr = crate::catalogs::condition_disable::load_disable_mgr_like_cpp(
        persistence,
        wow_data::DisableMgrRefsLikeCpp {
            map_store: Some(map_store),
            map_difficulty_store: Some(map_difficulty_store),
            spell_store: Some(spell_store),
            quest_store: Some(quest_store),
            criteria_store: Some(criteria_store),
            battlemaster_list_store: Some(battlemaster_list_store),
            ..Default::default()
        },
    )
    .await
    .context("Failed to query C++ disables")?;

    Ok(disable_mgr)
}

pub(crate) fn loot_drop_rates_like_cpp(configs: &WorldConfigSet) -> LootDropRatesLikeCpp {
    LootDropRatesLikeCpp {
        item_poor: world_config_f32(configs, "RATE_DROP_ITEM_POOR", 1.0),
        item_normal: world_config_f32(configs, "RATE_DROP_ITEM_NORMAL", 1.0),
        item_uncommon: world_config_f32(configs, "RATE_DROP_ITEM_UNCOMMON", 1.0),
        item_rare: world_config_f32(configs, "RATE_DROP_ITEM_RARE", 1.0),
        item_epic: world_config_f32(configs, "RATE_DROP_ITEM_EPIC", 1.0),
        item_legendary: world_config_f32(configs, "RATE_DROP_ITEM_LEGENDARY", 1.0),
        item_artifact: world_config_f32(configs, "RATE_DROP_ITEM_ARTIFACT", 1.0),
        item_referenced: world_config_f32(configs, "RATE_DROP_ITEM_REFERENCED", 1.0),
        item_referenced_amount: world_config_f32(configs, "RATE_DROP_ITEM_REFERENCED_AMOUNT", 1.0),
        money: world_config_f32(configs, "RATE_DROP_MONEY", 1.0),
        corpse_decay_looted: world_config_f32(configs, "RATE_CORPSE_DECAY_LOOTED", 0.5),
    }
}

pub(crate) fn reputation_rates_like_cpp(configs: &WorldConfigSet) -> ReputationRatesLikeCpp {
    ReputationRatesLikeCpp {
        gain: world_config_f32(configs, "RATE_REPUTATION_GAIN", 1.0),
        low_level_kill: world_config_f32(configs, "RATE_REPUTATION_LOWLEVEL_KILL", 1.0),
        low_level_quest: world_config_f32(configs, "RATE_REPUTATION_LOWLEVEL_QUEST", 1.0),
        recruit_a_friend_bonus: world_config_f32(
            configs,
            "RATE_REPUTATION_RECRUIT_A_FRIEND_BONUS",
            0.1,
        ),
        recruit_a_friend_distance: world_config_f32(
            configs,
            "CONFIG_MAX_RECRUIT_A_FRIEND_DISTANCE",
            100.0,
        ),
    }
}

pub(crate) fn repair_cost_rate_like_cpp(configs: &WorldConfigSet) -> f32 {
    world_config_f32(configs, "RATE_REPAIRCOST", 1.0).max(0.0)
}

/// C++ `RATE_DURABILITY_LOSS_ON_DEATH` (`World.cpp:710-721`), loaded as the
/// fraction consumed by `Player::DurabilityLossAll`.
///
/// C++ forces the value to 0.0 when the configured percentage is outside
/// `0..=100`; that legacy behaviour is reproduced rather than repaired.
pub(crate) fn durability_loss_on_death_rate_like_cpp(configs: &WorldConfigSet) -> f32 {
    let percent = world_config_f32(configs, "RATE_DURABILITY_LOSS_ON_DEATH", 10.0);
    if !(0.0..=100.0).contains(&percent) {
        return 0.0;
    }
    percent / 100.0
}

/// C++ `CONFIG_TRADE_LEVEL_REQ` (`LevelReq.Trade`, default 1) and
/// `CONFIG_ALLOW_TWO_SIDE_TRADE` (`AllowTwoSide.Trade`, default false),
/// `World.cpp:791,916`, read by `HandleInitiateTradeOpcode` (#38).
pub(crate) fn trade_policy_like_cpp(
    configs: &WorldConfigSet,
) -> wow_world::session::TradePolicyLikeCpp {
    wow_world::session::TradePolicyLikeCpp {
        trade_level_req: world_config_u32(configs, "CONFIG_TRADE_LEVEL_REQ", 1),
        allow_two_side_trade: world_config_bool(configs, "CONFIG_ALLOW_TWO_SIDE_TRADE", false),
    }
}

/// C++ `CONFIG_DEATH_SICKNESS_LEVEL`, `CONFIG_DEATH_CORPSE_RECLAIM_DELAY_*` and
/// `CONFIG_DEATH_BONES_*` (`World.cpp:1306-1310`), with the C++ defaults.
pub(crate) fn death_policy_like_cpp(configs: &WorldConfigSet) -> wow_world::DeathPolicyLikeCpp {
    let defaults = wow_world::DeathPolicyLikeCpp::default();
    wow_world::DeathPolicyLikeCpp {
        durability_loss_in_pvp: world_config_bool(
            configs,
            "CONFIG_DURABILITY_LOSS_IN_PVP",
            defaults.durability_loss_in_pvp,
        ),
        durability_loss_damage_chance: world_config_f32(
            configs,
            "RATE_DURABILITY_LOSS_DAMAGE",
            defaults.durability_loss_damage_chance,
        )
        .max(0.0),
        sickness_level: configs
            .get_int("CONFIG_DEATH_SICKNESS_LEVEL")
            .map(|value| value as i32)
            .unwrap_or(defaults.sickness_level),
        corpse_reclaim_delay_pvp: world_config_bool(
            configs,
            "CONFIG_DEATH_CORPSE_RECLAIM_DELAY_PVP",
            defaults.corpse_reclaim_delay_pvp,
        ),
        corpse_reclaim_delay_pve: world_config_bool(
            configs,
            "CONFIG_DEATH_CORPSE_RECLAIM_DELAY_PVE",
            defaults.corpse_reclaim_delay_pve,
        ),
        bones_world: world_config_bool(configs, "CONFIG_DEATH_BONES_WORLD", defaults.bones_world),
        bones_bg_or_arena: world_config_bool(
            configs,
            "CONFIG_DEATH_BONES_BG_OR_ARENA",
            defaults.bones_bg_or_arena,
        ),
    }
}

/// C++ `CONFIG_STATS_LIMITS_ENABLE`/`_DODGE`/`_PARRY`/`_BLOCK`/`_CRIT`
/// (`World.cpp:1664-1668`): the optional caps `Player::UpdateBlockPercentage`,
/// `UpdateDodgePercentage`, `UpdateParryPercentage` and `UpdateCritPercentage`
/// apply to their published percentages.
pub(crate) fn stats_limits_like_cpp(configs: &WorldConfigSet) -> wow_data::StatsLimitsLikeCpp {
    wow_data::StatsLimitsLikeCpp {
        enabled: world_config_bool(configs, "CONFIG_STATS_LIMITS_ENABLE", false),
        dodge: world_config_f32(configs, "CONFIG_STATS_LIMITS_DODGE", 95.0),
        parry: world_config_f32(configs, "CONFIG_STATS_LIMITS_PARRY", 95.0),
        block: world_config_f32(configs, "CONFIG_STATS_LIMITS_BLOCK", 95.0),
        crit: world_config_f32(configs, "CONFIG_STATS_LIMITS_CRIT", 95.0),
    }
}

/// C++ `World::setRegenRate` values (`World.cpp:615-623`) consumed by
/// `Player::Regenerate` and `Player::RegenerateHealth`.
pub(crate) fn player_regeneration_rates_like_cpp(
    configs: &WorldConfigSet,
) -> wow_world::PlayerRegenerationRatesLikeCpp {
    wow_world::PlayerRegenerationRatesLikeCpp {
        health: world_config_f32(configs, "RATE_HEALTH", 1.0),
        mana: world_config_f32(configs, "RATE_POWER_MANA", 1.0),
        rage_loss: world_config_f32(configs, "RATE_POWER_RAGE_LOSS", 1.0),
        focus: world_config_f32(configs, "RATE_POWER_FOCUS", 1.0),
        energy: world_config_f32(configs, "RATE_POWER_ENERGY", 1.0),
        runic_power_loss: world_config_f32(configs, "RATE_POWER_RUNIC_POWER_LOSS", 1.0),
    }
}

pub(crate) fn reset_schedule_like_cpp(configs: &WorldConfigSet) -> ResetSchedule {
    ResetSchedule {
        hour: world_config_u8(configs, "CONFIG_RESET_SCHEDULE_HOUR", 8),
        week_day: world_config_u8(configs, "CONFIG_RESET_SCHEDULE_WEEK_DAY", 2),
    }
}
