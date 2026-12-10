// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! World Server — composition library.
//!
//! Accepts WoW client connections after BNet authentication, performs the
//! world-server handshake (challenge → auth → encryption), creates a
//! WorldSession for each client, and dispatches packets to handlers.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::future::Future;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::pin::Pin;
use std::process::ExitCode;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering},
};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use tokio::sync::Notify;
use tokio::task::AbortHandle;
use tracing::{debug, info, warn};
use wow_config::{DatabaseInfo, LoadReport, WorldConfigSet};
use wow_core::{
    EQUIPMENT_SET_GUID_LIMIT_LIKE_CPP, EquipmentSetGuidGeneratorLikeCpp, IpLocationStore,
    Ipv4NetworkLikeCpp, ObjectGuid, ObjectGuidGenerator, Position,
    VOID_STORAGE_ITEM_ID_LIMIT_LIKE_PACKET_GUID, VoidStorageItemIdGeneratorLikeCpp, guid::HighGuid,
    scan_local_ipv4_networks_like_cpp,
};
use wow_database::{
    CharStatements, CharacterDatabase, HotfixDatabase, ItemGuidAllocatorAdvisoryLockLikeCpp,
    LoginBattlePetPersistenceLikeCpp, LoginDatabase, LoginStatements, SqlResult, SqlTransaction,
    StatementDef, WorldDatabase, WorldStatements, warn_about_sync_queries_scope_like_cpp,
};
use wow_instances::{InstanceLockMgr, MapDb2Entries, ResetSchedule};
use wow_loot::{
    LootConditionId, LootConditionLinkReport, LootConditionReferenceUseLikeCpp,
    LootReferenceCheckReport, LootStore, LootStoreKind, LootStores, LootTemplateRow,
    check_loot_condition_links_like_cpp, check_loot_condition_references_like_cpp,
    check_loot_references_like_cpp, loot_store_kind_for_condition_source_type_like_cpp,
};
use wow_network::session_mgr::SessionManager;
use wow_network::world_socket::{AccountInfo, AccountLookup};
use wow_network::{SocketTimeoutsLikeCpp, WorldListenerPolicyLikeCpp};
use wow_packet::{
    ServerPacket,
    packets::chat::{ChatMsg, ChatPkt},
};
use wow_persistence::{
    RespawnPersistenceKeyLikeCpp, RespawnPersistenceLoadOutcomeLikeCpp,
    RespawnPersistenceMutationKeyLikeCpp, RespawnPersistenceMutationLikeCpp,
    RespawnPersistenceMutationOutcomeLikeCpp, RespawnPersistencePortLikeCpp,
    RespawnPersistenceRowLikeCpp,
};
use wow_social::group::{
    GroupDbRowLikeCpp, GroupLoadSummaryLikeCpp, GroupMemberCharacterLikeCpp,
    GroupMemberDbRowLikeCpp, GroupRegistry, PendingInvites, ReadyCheckEventLikeCpp,
    load_groups_from_db_rows_like_cpp, tick_all_group_ready_checks_like_cpp,
};
use wow_world::session::directory::PlayerRegistry;
use wow_world::session::mailbox::{
    GameEventQuestCompleteCommandLikeCpp, GameEventQuestCompleteResponseLikeCpp,
    KickLikeCppCommand, ResetSeasonalQuestStatusCommand, SendVisibleObjectValuesUpdateCommand,
    SessionCommand, WorldSessionShutdownFlushLikeCppCommand,
    WorldSessionShutdownFlushResultLikeCpp,
};
use wow_world::{
    BattlePetAccountRegistryLikeCpp, ChatFloodConfigLikeCpp, ChatLevelRequirementsLikeCpp,
    ChatListenRangesLikeCpp, LootDropRatesLikeCpp, MMapRuntimeConfigLikeCpp,
    PacketSpoofConfigLikeCpp, ReputationRatesLikeCpp, SharedCanonicalMapManager,
    WorldMMapPathfinderWorkerLikeCpp, WorldSession,
    conditions::{
        ConditionMapRef, ConditionMapStateSnapshot, is_spawn_group_meeting_map_conditions_like_cpp,
    },
    entity_update_bridge::unit_values_update_to_packet,
};

mod account_lookup;
mod area;
mod handler_registry;
mod module_hooks;
mod session_resources;

pub(crate) use world_static_data::{
    catalogs, hotfix, hotfix_delivery_metadata, player, skill_world_rules, spell,
    static_data_overlay, world,
};
pub(crate) use wow_world_spawn::{
    creature_loaded_grid, gameobject_loaded_grid, spawn_store_loader,
};

use account_lookup::DbAccountLookup;
use session_resources::{
    SessionCoreCapabilitiesLikeCpp, SessionInventoryCapabilitiesLikeCpp,
    SessionPlayerCatalogCapabilitiesLikeCpp, SessionProgressionCapabilitiesLikeCpp,
    SessionRealmCapabilitiesLikeCpp, SessionResources, SessionRuntimePolicyCapabilitiesLikeCpp,
    SessionSpellCatalogCapabilitiesLikeCpp, SessionWorldCatalogCapabilitiesLikeCpp,
};

pub use handler_registry::compose_packet_handlers_like_cpp;

const WORLD_CONFIG_CANDIDATES: &[&str] = &[
    "worldserver.conf",
    "worldserver.conf.dist",
    "WorldServer.conf",
    "WorldServer.conf.dist",
];

fn next_item_guid_allocator_start_like_cpp(max_persisted_guid: Option<u64>) -> Result<i64> {
    let next = max_persisted_guid
        .unwrap_or(0)
        .checked_add(1)
        .context("item_instance GUID counter overflow")?;
    let next = i64::try_from(next)
        .context("item_instance GUID counter exceeds the supported integer range")?;
    let generator_limit = ObjectGuid::max_counter(HighGuid::Item) - 1;
    if next >= generator_limit {
        bail!(
            "item_instance GUID allocator start {next} is outside HighGuid::Item generator range (must be below {generator_limit})"
        );
    }
    Ok(next)
}

fn next_equipment_set_guid_allocator_start_like_cpp(
    max_persisted_guid: Option<u64>,
) -> Result<u64> {
    let next = max_persisted_guid
        .unwrap_or(0)
        .checked_add(1)
        .context("equipment-set GUID counter overflow")?;
    if next >= EQUIPMENT_SET_GUID_LIMIT_LIKE_CPP {
        bail!(
            "equipment-set GUID allocator start {next} is outside the C++ generator range (must be below {EQUIPMENT_SET_GUID_LIMIT_LIKE_CPP})"
        );
    }
    Ok(next)
}

fn next_void_storage_item_id_allocator_start_like_cpp(
    max_persisted_id: Option<u64>,
) -> Result<u64> {
    let next = max_persisted_id
        .unwrap_or(0)
        .checked_add(1)
        .context("void-storage item ID counter overflow")?;
    if next >= VOID_STORAGE_ITEM_ID_LIMIT_LIKE_PACKET_GUID {
        bail!(
            "void-storage item ID allocator start {next} is outside the packet GUID counter range (must be below {VOID_STORAGE_ITEM_ID_LIMIT_LIKE_PACKET_GUID})"
        );
    }
    Ok(next)
}

// The first four statements mirror C++ `ObjectMgr::SetHighestGuids`. C++ does
// not clean orphaned stored-loot rows, but Rust loads those rows by item GUID on
// demand; clean them before publishing the allocator so a future item cannot
// inherit loot left behind by a deleted container.
const ITEM_GUID_DANGLING_REFERENCE_CLEANUP_STATEMENTS_LIKE_CPP: [CharStatements; 6] = [
    CharStatements::DEL_INVALID_CHAR_INVENTORY_ITEM_GUIDS,
    CharStatements::DEL_INVALID_MAIL_ITEM_GUIDS,
    CharStatements::DEL_INVALID_AUCTION_ITEM_GUIDS,
    CharStatements::DEL_INVALID_GUILD_BANK_ITEM_GUIDS,
    CharStatements::DEL_INVALID_ITEM_LOOT_ITEMS_GUIDS,
    CharStatements::DEL_INVALID_ITEM_LOOT_MONEY_GUIDS,
];

fn item_guid_reference_cleanup_transaction_like_cpp(
    char_db: &CharacterDatabase,
    next_item_guid: u64,
) -> SqlTransaction {
    let mut transaction = SqlTransaction::new();
    for statement_id in ITEM_GUID_DANGLING_REFERENCE_CLEANUP_STATEMENTS_LIKE_CPP {
        let mut statement = char_db.prepare(statement_id);
        statement.set_u64(0, next_item_guid);
        transaction.append(statement);
    }
    transaction
}
const WORLD_CONFIG_DIR: &str = "worldserver.conf.d";
const RUSTYCORE_LEGACY_CREATURE_GLOBAL_RUNTIME_CONFIG: &str =
    "RustyCore.LegacyCreatureGlobalRuntime";
const RUSTYCORE_CANONICAL_CREATURE_RUNTIME_CONFIG: &str = "RustyCore.CanonicalCreatureRuntime";
const DEFAULT_RESPAWN_MIN_CHECK_INTERVAL_MS: u32 = 5_000;
const RESPAWN_DB_RETRY_INITIAL_DELAY: Duration = Duration::from_secs(1);
const RESPAWN_DB_RETRY_MAX_DELAY: Duration = Duration::from_secs(30);
const RESPAWN_DB_PRODUCER_STOP_TIMEOUT: Duration = Duration::from_secs(10);
const RESPAWN_DB_WRITER_DRAIN_TIMEOUT: Duration = Duration::from_secs(10);
const CREATURE_TYPE_MECHANICAL_LIKE_CPP: u32 = 9;
const CREATURE_TYPE_FLAG_BOSS_MOB_LIKE_CPP: u32 = 0x0001_0000;
const HARDCODED_DEVELOPMENT_REALM_CATEGORY_ID_LIKE_CPP: u32 = 1;
const CFG_CATEGORIES_CHARSET_RUSSIAN_LIKE_CPP: u8 = 0x04;

mod respawn_retry;
use respawn_retry::{
    RespawnDbAttemptLikeCpp, RespawnDbMutationAckLikeCpp, RespawnDbRetryQueueLikeCpp,
};

type SharedCanonicalSpawnMetadataLikeCpp =
    Arc<Mutex<spawn_store_loader::CanonicalSpawnMetadataLikeCpp>>;
type SharedWorldStateMgrLikeCpp = Arc<Mutex<spawn_store_loader::WorldStateMgrLikeCpp>>;
type SharedRealmListLikeCpp = Arc<Mutex<RealmListSnapshotLikeCpp>>;

mod process;
use process::*;

// ── Main ─────────────────────────────────────────────────────────

mod app;
pub use app::{run, run_with_composition, run_with_modules};

async fn set_realm_online(login_db: &LoginDatabase, realm_id: u16) -> Result<()> {
    login_db
        .direct_execute(&set_realm_online_sql_like_cpp(realm_id))
        .await
        .context("Failed to mark realm online")?;

    info!("Realm {realm_id} marked online");
    Ok(())
}

async fn clear_online_accounts_like_cpp(
    login_db: &LoginDatabase,
    character_db: &CharacterDatabase,
    realm_id: u16,
) -> Result<()> {
    let [account_sql, character_sql, battleground_sql] =
        clear_online_accounts_sql_like_cpp(realm_id);

    login_db
        .direct_execute(&account_sql)
        .await
        .context("Failed to clear stale online account flags")?;
    character_db
        .direct_execute(&character_sql)
        .await
        .context("Failed to clear stale online character flags")?;
    character_db
        .direct_execute(&battleground_sql)
        .await
        .context("Failed to clear stale battleground instance ids")?;

    info!("Cleared stale online account state for realm {realm_id}");
    Ok(())
}

fn clear_online_accounts_sql_like_cpp(realm_id: u16) -> [String; 3] {
    [
        format!(
            "UPDATE account SET online = 0 WHERE online > 0 AND id IN (SELECT acctid FROM realmcharacters WHERE realmid = {realm_id})"
        ),
        "UPDATE characters SET online = 0 WHERE online <> 0".to_string(),
        "UPDATE character_battleground_data SET instanceId = 0".to_string(),
    ]
}

fn create_pid_file_from_config_like_cpp() -> Result<Option<u32>> {
    let pid_file = wow_config::get_string_default("PidFile", "");
    if pid_file.is_empty() {
        return Ok(None);
    }

    let pid = create_pid_file_like_cpp(&pid_file)
        .with_context(|| format!("Cannot create PID file {pid_file}"))?;
    info!("Daemon PID: {pid}");
    Ok(Some(pid))
}

fn create_pid_file_like_cpp(path: impl AsRef<std::path::Path>) -> std::io::Result<u32> {
    let pid = std::process::id();
    std::fs::write(path, pid.to_string())?;
    Ok(pid)
}

fn load_ip_location_from_config_like_cpp() -> IpLocationStore {
    info!("Loading IP Location Database...");
    let database_file_path = wow_config::get_string_default("IPLocationFile", "");
    if database_file_path.is_empty() {
        return IpLocationStore::default();
    }

    if !PathBuf::from(&database_file_path).exists() {
        tracing::error!("IPLocation: No ip database file exists ({database_file_path}).");
        return IpLocationStore::default();
    }

    let contents = match std::fs::read_to_string(&database_file_path) {
        Ok(contents) => contents,
        Err(error) => {
            tracing::error!(
                "IPLocation: Ip database file ({database_file_path}) can not be opened: {error}"
            );
            return IpLocationStore::default();
        }
    };

    let store = IpLocationStore::from_csv_like_cpp(&contents);
    info!(">> Loaded {} ip location entries.", store.len());
    store
}

async fn set_realm_offline(login_db: &LoginDatabase, realm_id: u16) -> Result<()> {
    login_db
        .direct_execute(&set_realm_offline_sql_like_cpp(realm_id))
        .await
        .context("Failed to mark realm offline")?;

    info!("Realm {realm_id} marked offline");
    Ok(())
}

fn set_realm_offline_sql_like_cpp(realm_id: u16) -> String {
    const REALM_FLAG_OFFLINE: u8 = 0x02;
    format!("UPDATE realmlist SET flag = flag | {REALM_FLAG_OFFLINE} WHERE id = {realm_id}")
}

fn set_realm_online_sql_like_cpp(realm_id: u16) -> String {
    const REALM_FLAG_OFFLINE: u8 = 0x02;
    format!(
        "UPDATE realmlist SET flag = flag & ~{REALM_FLAG_OFFLINE}, population = 0 WHERE id = {realm_id}"
    )
}

fn db_keepalive_interval_minutes_like_cpp(configs: &WorldConfigSet) -> u32 {
    world_config_u32(configs, "CONFIG_DB_PING_INTERVAL", 30)
}

const REQUIRED_TDB_VERSION_LIKE_CPP: &str = "TDB 343.24081";
const REQUIRED_TDB_CACHE_ID_LIKE_CPP: i32 = 24081;
const UNKNOWN_WORLD_DATABASE_LIKE_CPP: &str = "Unknown world database.";

#[derive(Debug, Clone, PartialEq, Eq)]
struct WorldDbVersionLikeCpp {
    db_version: String,
    cache_id: i32,
}

fn world_db_version_matches_required_like_cpp(version: &WorldDbVersionLikeCpp) -> bool {
    version.db_version == REQUIRED_TDB_VERSION_LIKE_CPP
        && version.cache_id == REQUIRED_TDB_CACHE_ID_LIKE_CPP
}

fn world_db_version_mismatch_message_like_cpp(version: Option<&WorldDbVersionLikeCpp>) -> String {
    let found = version
        .map(|version| format!("{} / cache_id {}", version.db_version, version.cache_id))
        .unwrap_or_else(|| UNKNOWN_WORLD_DATABASE_LIKE_CPP.to_string());

    format!(
        "World database version mismatch: expected {REQUIRED_TDB_VERSION_LIKE_CPP} / cache_id {REQUIRED_TDB_CACHE_ID_LIKE_CPP}, found {found}"
    )
}

async fn load_world_db_version_like_cpp(
    world_db: &WorldDatabase,
) -> Result<Option<WorldDbVersionLikeCpp>> {
    let stmt = world_db.prepare(WorldStatements::SEL_WORLD_DB_VERSION);
    let result = world_db
        .query(&stmt)
        .await
        .context("Failed to query world database version")?;

    if result.is_empty() {
        return Ok(None);
    }

    let db_version = result.read_string(0);
    if db_version.is_empty() {
        return Ok(None);
    }

    Ok(Some(WorldDbVersionLikeCpp {
        db_version,
        cache_id: result.try_read(1).unwrap_or(0),
    }))
}

async fn verify_world_db_version_like_cpp(world_db: &WorldDatabase) -> Result<()> {
    let version = load_world_db_version_like_cpp(world_db).await?;
    if version
        .as_ref()
        .is_some_and(world_db_version_matches_required_like_cpp)
    {
        let version = version.expect("checked Some above");
        info!(
            db_version = %version.db_version,
            cache_id = version.cache_id,
            "Using World DB"
        );
        return Ok(());
    }

    anyhow::bail!(
        "{}",
        world_db_version_mismatch_message_like_cpp(version.as_ref())
    );
}

#[cfg(test)]
fn db_keepalive_sql_like_cpp() -> &'static str {
    wow_database::database::KEEP_ALIVE_SQL_LIKE_CPP
}

fn db_keepalive_database_names_like_cpp() -> [&'static str; 3] {
    ["Character", "Login", "World"]
}

fn realms_state_update_delay_secs_like_cpp() -> u32 {
    wow_config::get_value_default("RealmsStateUpdateDelay", 10i32).max(0) as u32
}

fn normalize_realm_type_like_cpp(icon: u8) -> u8 {
    if icon == REALM_TYPE_FFA_PVP_LIKE_CPP {
        return REALM_TYPE_PVP_LIKE_CPP;
    }

    if icon >= MAX_CLIENT_REALM_TYPE_LIKE_CPP {
        return REALM_TYPE_NORMAL_LIKE_CPP;
    }

    icon
}

fn is_pvp_realm_type_like_cpp(icon: u32) -> bool {
    matches!(
        icon,
        value if value == u32::from(REALM_TYPE_PVP_LIKE_CPP)
            || value == u32::from(REALM_TYPE_RPPVP_LIKE_CPP)
            || value == u32::from(REALM_TYPE_FFA_PVP_LIKE_CPP)
    )
}

fn is_ffa_pvp_realm_type_like_cpp(icon: u32) -> bool {
    icon == u32::from(REALM_TYPE_FFA_PVP_LIKE_CPP)
}

fn normalize_realm_security_level_like_cpp(level: u8) -> u8 {
    level.min(SEC_ADMINISTRATOR_LIKE_CPP)
}

fn normalized_realm_name_like_cpp(name: &str) -> String {
    name.chars()
        .filter(|ch| !ch.is_ascii_whitespace())
        .collect()
}

fn realm_list_entry_from_row_like_cpp(row: RealmListRawRowLikeCpp) -> RealmListEntryLikeCpp {
    let id = RealmHandleLikeCpp::new_like_cpp(row.region, row.battlegroup, row.realm_id);
    let normalized_name = normalized_realm_name_like_cpp(&row.name);
    RealmListEntryLikeCpp {
        id,
        build: row.build,
        name: row.name,
        normalized_name,
        address: row.address,
        local_address: row.local_address,
        port: row.port,
        icon: normalize_realm_type_like_cpp(row.icon),
        flag: row.flag,
        timezone: row.timezone,
        allowed_security_level: normalize_realm_security_level_like_cpp(row.allowed_security_level),
        population: row.population,
    }
}

fn realm_list_snapshot_from_result_like_cpp(result: &mut SqlResult) -> RealmListSnapshotLikeCpp {
    let mut snapshot = RealmListSnapshotLikeCpp::default();
    if result.is_empty() {
        return snapshot;
    }

    loop {
        let Some(fields) = result.fetch_like_cpp() else {
            break;
        };
        let entry = realm_list_entry_from_row_like_cpp(RealmListRawRowLikeCpp {
            realm_id: fields.try_read(0).unwrap_or(0),
            name: fields.read_string(1),
            address: fields.read_string(2),
            local_address: fields.read_string(3),
            port: fields.try_read(4).unwrap_or(0),
            icon: fields.try_read(5).unwrap_or(REALM_TYPE_NORMAL_LIKE_CPP),
            flag: fields.try_read(6).unwrap_or(0),
            timezone: fields.try_read(7).unwrap_or(0),
            allowed_security_level: fields.try_read(8).unwrap_or(SEC_ADMINISTRATOR_LIKE_CPP),
            population: fields.try_read(9).unwrap_or(0.0),
            build: fields.try_read(10).unwrap_or(0),
            region: fields.try_read(11).unwrap_or(0),
            battlegroup: fields.try_read(12).unwrap_or(0),
        });

        snapshot
            .sub_regions
            .insert(entry.id.sub_region_address_like_cpp());
        snapshot.realms.insert(entry.id, entry);

        if !result.next_row() {
            break;
        }
    }

    snapshot
}

async fn update_realm_list_once_like_cpp(
    login_db: &LoginDatabase,
    realm_list: &SharedRealmListLikeCpp,
) -> Result<RealmListRefreshSummaryLikeCpp> {
    let stmt = login_db.prepare(LoginStatements::SEL_REALMLIST);
    let mut result = login_db
        .query(&stmt)
        .await
        .context("Failed to query C++ LOGIN_SEL_REALMLIST")?;
    let next_snapshot = realm_list_snapshot_from_result_like_cpp(&mut result);
    let mut realm_list = realm_list.lock().expect("realm list mutex poisoned");
    Ok(realm_list.replace_like_cpp(next_snapshot))
}

fn spawn_realm_list_update_loop_like_cpp(
    login_db: LoginDatabase,
    realm_list: SharedRealmListLikeCpp,
    update_interval_secs: u32,
) -> Option<tokio::task::JoinHandle<()>> {
    if update_interval_secs == 0 {
        warn!("RealmsStateUpdateDelay is 0; RealmList background refresh disabled");
        return None;
    }

    Some(tokio::spawn(async move {
        let interval = Duration::from_secs(u64::from(update_interval_secs));
        loop {
            tokio::time::sleep(interval).await;
            match update_realm_list_once_like_cpp(&login_db, &realm_list).await {
                Ok(summary) => {
                    debug!(
                        realms = summary.realms,
                        sub_regions = summary.sub_regions,
                        added = summary.added,
                        updated = summary.updated,
                        removed = summary.removed,
                        "Updated RealmList from realmlist like C++"
                    );
                }
                Err(error) => {
                    warn!("RealmList background refresh failed: {error:#}");
                }
            }
        }
    }))
}

fn spawn_db_keepalive_loop_like_cpp(
    character_db: Arc<CharacterDatabase>,
    login_db: Arc<LoginDatabase>,
    world_db: Arc<WorldDatabase>,
    interval_minutes: u32,
) -> Option<tokio::task::JoinHandle<()>> {
    if interval_minutes == 0 {
        warn!("MaxPingTime is 0; database keep-alive loop disabled");
        return None;
    }

    Some(tokio::spawn(async move {
        let [character_name, login_name, world_name] = db_keepalive_database_names_like_cpp();
        let interval = Duration::from_secs(u64::from(interval_minutes) * 60);
        loop {
            tokio::time::sleep(interval).await;
            debug!("Ping MySQL to keep connection alive");
            keepalive_mysql_database_like_cpp(character_name, &character_db).await;
            keepalive_mysql_database_like_cpp(login_name, &login_db).await;
            keepalive_mysql_database_like_cpp(world_name, &world_db).await;
        }
    }))
}

async fn keepalive_mysql_database_like_cpp<S: StatementDef>(
    name: &str,
    db: &wow_database::Database<S>,
) {
    if let Err(error) = db.keep_alive_like_cpp().await {
        warn!("MySQL keep-alive failed for {name} database: {error}");
    }
}

mod shutdown;
use shutdown::*;

mod bootstrap;
use bootstrap::*;

async fn load_loot_stores_like_cpp(
    world_db: &WorldDatabase,
    item_store: &wow_data::ItemStore,
) -> Result<LootStores> {
    let mut stores = LootStores::new();

    for kind in LootStoreKind::ALL_LIKE_CPP {
        let rows = load_loot_template_rows_like_cpp(world_db, kind).await?;
        let mut store = LootStore::for_kind_like_cpp(kind);
        let accepted = store
            .load_rows_like_cpp(rows, |item_id| item_store.get(item_id).is_some())
            .map_err(|err| anyhow::anyhow!("invalid loot row in {:?}: {:?}", kind, err))?;
        info!(
            table = store.definition().table_name,
            entry_name = store.definition().entry_name,
            rates_allowed = store.definition().rates_allowed,
            accepted_rows = accepted,
            template_ids = store.templates().len(),
            "Loaded C++ loot template store foundation"
        );
        stores.insert(kind, store);
    }

    Ok(stores)
}

fn log_loot_reference_report_like_cpp(report: &LootReferenceCheckReport) {
    if report.is_clean() {
        info!("C++ loot reference verification completed with no gaps");
        return;
    }

    for reference_use in &report.missing_references {
        let store_definition = reference_use.store_kind.definition_like_cpp();
        tracing::warn!(
            table = store_definition.table_name,
            entry = reference_use.entry,
            item_id = reference_use.item_id,
            reference = reference_use.reference,
            "C++ loot reference verification found missing reference_loot_template entry"
        );
    }

    for reference_id in &report.unused_reference_ids {
        tracing::warn!(
            table = LootStoreKind::Reference.definition_like_cpp().table_name,
            entry = *reference_id,
            "C++ loot reference verification found unused reference_loot_template entry"
        );
    }
}

fn log_loot_condition_link_report_like_cpp(report: &LootConditionLinkReport) {
    if report.is_clean() {
        info!(
            linked_conditions = report.linked,
            "C++ loot condition structural linking completed with no gaps"
        );
        return;
    }

    for condition_id in &report.unsupported_source_types {
        tracing::warn!(
            source_type = condition_id.source_type,
            source_group = condition_id.source_group,
            source_entry = condition_id.source_entry,
            "C++ loot condition structural linking found unsupported loot condition source type"
        );
    }

    for missing in &report.missing_templates {
        let store_definition = missing.store_kind.definition_like_cpp();
        tracing::warn!(
            table = store_definition.table_name,
            source_type = missing.condition_id.source_type,
            source_group = missing.condition_id.source_group,
            source_entry = missing.condition_id.source_entry,
            "C++ loot condition structural linking found missing loot template"
        );
    }

    for missing in &report.missing_item_templates {
        let store_definition = missing.store_kind.definition_like_cpp();
        tracing::warn!(
            table = store_definition.table_name,
            source_type = missing.condition_id.source_type,
            source_group = missing.condition_id.source_group,
            source_entry = missing.condition_id.source_entry,
            "C++ loot condition structural linking found missing item template for SourceEntry"
        );
    }

    for missing in &report.missing_template_items {
        let store_definition = missing.store_kind.definition_like_cpp();
        tracing::warn!(
            table = store_definition.table_name,
            source_type = missing.condition_id.source_type,
            source_group = missing.condition_id.source_group,
            source_entry = missing.condition_id.source_entry,
            "C++ loot condition structural linking found SourceEntry absent from loot template"
        );
    }

    for missing in &report.missing_reference_templates {
        tracing::warn!(
            source_type = missing.condition_id.source_type,
            source_group = missing.condition_id.source_group,
            source_entry = missing.condition_id.source_entry,
            reference_id = missing.reference_id,
            "C++ loot condition structural linking found missing condition reference template"
        );
    }
}

async fn load_loot_condition_ids_like_cpp(
    world_db: &WorldDatabase,
) -> Result<Vec<LootConditionId>> {
    let stmt = world_db.prepare(WorldStatements::SEL_LOOT_TEMPLATE_CONDITION_IDS);
    let mut result = world_db.query(&stmt).await?;
    let mut condition_ids = Vec::new();

    if result.is_empty() {
        return Ok(condition_ids);
    }

    loop {
        condition_ids.push(LootConditionId {
            source_type: result.try_read::<i32>(0).unwrap_or(0),
            source_group: result.try_read::<u32>(1).unwrap_or(0),
            source_entry: result.try_read::<u32>(2).unwrap_or(0),
        });

        if !result.next_row() {
            break;
        }
    }

    Ok(condition_ids)
}

async fn load_loot_condition_reference_uses_like_cpp(
    world_db: &WorldDatabase,
) -> Result<Vec<LootConditionReferenceUseLikeCpp>> {
    let stmt = world_db.prepare(WorldStatements::SEL_LOOT_TEMPLATE_CONDITION_REFERENCE_USES);
    let mut result = world_db.query(&stmt).await?;
    let mut reference_uses = Vec::new();

    if result.is_empty() {
        return Ok(reference_uses);
    }

    loop {
        reference_uses.push(LootConditionReferenceUseLikeCpp {
            condition_id: LootConditionId {
                source_type: result.try_read::<i32>(0).unwrap_or(0),
                source_group: result.try_read::<u32>(1).unwrap_or(0),
                source_entry: result.try_read::<u32>(2).unwrap_or(0),
            },
            reference_id: result.try_read::<u32>(3).unwrap_or(0),
        });

        if !result.next_row() {
            break;
        }
    }

    Ok(reference_uses)
}

async fn load_condition_reference_template_ids_like_cpp(
    world_db: &WorldDatabase,
) -> Result<Vec<u32>> {
    let stmt = world_db.prepare(WorldStatements::SEL_CONDITION_REFERENCE_TEMPLATE_IDS);
    let mut result = world_db.query(&stmt).await?;
    let mut template_ids = Vec::new();

    if result.is_empty() {
        return Ok(template_ids);
    }

    loop {
        template_ids.push(result.try_read::<u32>(0).unwrap_or(0));

        if !result.next_row() {
            break;
        }
    }

    Ok(template_ids)
}

async fn load_loot_template_rows_like_cpp(
    world_db: &WorldDatabase,
    kind: LootStoreKind,
) -> Result<Vec<LootTemplateRow>> {
    let statement = loot_store_all_rows_statement_like_cpp(kind);
    let stmt = world_db.prepare(statement);
    let mut result = world_db.query(&stmt).await?;
    let mut rows = Vec::new();

    if result.is_empty() {
        return Ok(rows);
    }

    loop {
        // Trinity's QuestRequired column is a signed TINYINT(1). Reading it
        // as u8 makes sqlx reject the signed MySQL type; defaulting that
        // decode failure to zero turns every quest-only drop into normal
        // loot. Fail startup instead of silently disabling the quest gate.
        let quest_required = result
            .try_read::<i8>(4)
            .with_context(|| format!("failed to decode {kind:?} loot QuestRequired as TINYINT"))?;
        rows.push(LootTemplateRow {
            entry: result.try_read::<u32>(0).unwrap_or(0),
            item: wow_loot::LootStoreItem {
                item_id: result.try_read::<u32>(1).unwrap_or(0),
                reference: result.try_read::<u32>(2).unwrap_or(0),
                chance: result.try_read::<f32>(3).unwrap_or(0.0),
                needs_quest: loot_quest_required_from_signed_db_like_cpp(quest_required),
                loot_mode: result.try_read::<u16>(5).unwrap_or(0),
                group_id: result.try_read::<u8>(6).unwrap_or(0),
                min_count: result.try_read::<u8>(7).unwrap_or(0),
                max_count: result.try_read::<u8>(8).unwrap_or(0),
            },
        });

        if !result.next_row() {
            break;
        }
    }

    Ok(rows)
}

const fn loot_quest_required_from_signed_db_like_cpp(value: i8) -> bool {
    value != 0
}

fn loot_store_all_rows_statement_like_cpp(kind: LootStoreKind) -> WorldStatements {
    match kind {
        LootStoreKind::Creature => WorldStatements::SEL_CREATURE_LOOT_TEMPLATE_ALL_ROWS,
        LootStoreKind::Disenchant => WorldStatements::SEL_DISENCHANT_LOOT_TEMPLATE_ALL_ROWS,
        LootStoreKind::Fishing => WorldStatements::SEL_FISHING_LOOT_TEMPLATE_ALL_ROWS,
        LootStoreKind::Gameobject => WorldStatements::SEL_GAMEOBJECT_LOOT_TEMPLATE_ALL_ROWS,
        LootStoreKind::Item => WorldStatements::SEL_ITEM_LOOT_TEMPLATE_ALL_ROWS,
        LootStoreKind::Mail => WorldStatements::SEL_MAIL_LOOT_TEMPLATE_ALL_ROWS,
        LootStoreKind::Milling => WorldStatements::SEL_MILLING_LOOT_TEMPLATE_ALL_ROWS,
        LootStoreKind::Pickpocketing => WorldStatements::SEL_PICKPOCKETING_LOOT_TEMPLATE_ALL_ROWS,
        LootStoreKind::Prospecting => WorldStatements::SEL_PROSPECTING_LOOT_TEMPLATE_ALL_ROWS,
        LootStoreKind::Reference => WorldStatements::SEL_REFERENCE_LOOT_TEMPLATE_ALL_ROWS,
        LootStoreKind::Skinning => WorldStatements::SEL_SKINNING_LOOT_TEMPLATE_ALL_ROWS,
        LootStoreKind::Spell => WorldStatements::SEL_SPELL_LOOT_TEMPLATE_ALL_ROWS,
    }
}


mod session_factory;
use session_factory::*;

mod runtime;
use runtime::*;
// #1263 F6-8D2: the isolated admitted creature execution adapter, exported for
// the F6-8D2 regressions; production runs the executor from the canonical map
// update loop (`canonical_creature_runtime.rs`).
pub use runtime::isolated_creature_execution::{
    IsolatedAdmittedCreatureExecutionOutcomeLikeCpp, IsolatedCreatureExecutionRefusalLikeCpp,
    run_isolated_admitted_creature_execution_for_tick_like_cpp,
};

#[cfg(test)]
#[path = "main_tests.rs"]
mod tests;
