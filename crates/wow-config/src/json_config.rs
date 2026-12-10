// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Typed JSON configuration and offline JSON Schema validation foundation (#260).
//!
//! Typed Rust structs are the canonical model for migrated non-secret server
//! configuration sections. Schemas are generated deterministically via
//! `schemars` and validated strictly offline via `jsonschema` (remote HTTP and
//! arbitrary file reference resolution are disabled at compile time).
//!
//! Precedence matches legacy `.conf` loading:
//! `immutable Rust defaults -> primary JSON file -> sorted *.json directory overlays -> TC_* env`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use schemars::{JsonSchema, schema_for};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::store::{LoadReport, env_key_for_ini_key};

/// Which server binary a typed JSON configuration document targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JsonServerKind {
    World,
    Bnet,
}

impl JsonServerKind {
    #[must_use]
    pub const fn schema_filename(self) -> &'static str {
        match self {
            Self::World => "worldserver.schema.json",
            Self::Bnet => "bnetserver.schema.json",
        }
    }
}

/// Shared network bind address settings reused by `world-server` and `bnet-server`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ServerBindConfig {
    /// IP address the server binds its TCP listeners to (maps to `BindIP` / `TC_BIND_IP`).
    #[serde(default = "default_bind_ip")]
    #[schemars(length(min = 1, max = 253))]
    pub bind_ip: String,
}

impl Default for ServerBindConfig {
    fn default() -> Self {
        Self {
            bind_ip: default_bind_ip(),
        }
    }
}

fn default_bind_ip() -> String {
    "0.0.0.0".to_owned()
}

/// Non-secret network settings consumed by `world-server`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorldNetworkJsonConfig {
    /// IP address the world and instance listeners bind to (`BindIP`).
    #[serde(flatten)]
    pub bind: ServerBindConfig,
    /// Primary realm world TCP listener port (`WorldServerPort`, default 8085).
    #[serde(default = "default_world_server_port")]
    #[schemars(range(min = 1, max = 65535))]
    pub world_server_port: u16,
    /// Instance TCP listener port (`InstanceServerPort`, default 8086).
    #[serde(default = "default_instance_server_port")]
    #[schemars(range(min = 1, max = 65535))]
    pub instance_server_port: u16,
    /// Realm identifier matching `auth.realmlist.id` (`RealmID`, default 1).
    #[serde(default = "default_realm_id")]
    #[schemars(range(min = 1, max = 65535))]
    pub realm_id: u32,
}

impl Default for WorldNetworkJsonConfig {
    fn default() -> Self {
        Self {
            bind: ServerBindConfig::default(),
            world_server_port: default_world_server_port(),
            instance_server_port: default_instance_server_port(),
            realm_id: default_realm_id(),
        }
    }
}

const fn default_world_server_port() -> u16 {
    8085
}

const fn default_instance_server_port() -> u16 {
    8086
}

const fn default_realm_id() -> u32 {
    1
}

/// Non-secret runtime capacity and save-cadence settings consumed by `world-server`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorldRuntimeJsonConfig {
    /// Maximum concurrent non-GM players (`PlayerLimit`, -1 = unlimited, default 100).
    #[serde(default = "default_player_limit")]
    #[schemars(range(min = -1, max = 100_000))]
    pub player_limit: i32,
    /// Periodic player save interval in milliseconds (`PlayerSaveInterval`, default 900000).
    #[serde(default = "default_player_save_interval_ms")]
    #[schemars(range(min = 1_000, max = 86_400_000))]
    pub player_save_interval_ms: u32,
    /// Number of map update worker threads (`MapUpdate.Threads`, 0..=64, default 1).
    #[serde(default = "default_map_update_threads")]
    #[schemars(range(min = 0, max = 64))]
    pub map_update_threads: u32,
}

impl Default for WorldRuntimeJsonConfig {
    fn default() -> Self {
        Self {
            player_limit: default_player_limit(),
            player_save_interval_ms: default_player_save_interval_ms(),
            map_update_threads: default_map_update_threads(),
        }
    }
}

const fn default_player_limit() -> i32 {
    100
}

const fn default_player_save_interval_ms() -> u32 {
    900_000
}

const fn default_map_update_threads() -> u32 {
    1
}

/// Typed JSON configuration root for `world-server` (non-secret migrated vertical).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorldServerJsonConfig {
    /// Optional local JSON Schema reference for editor validation and completion.
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    /// Listener bind address, ports, and realm identity.
    #[serde(default)]
    pub network: WorldNetworkJsonConfig,
    /// Player capacity, periodic save cadence, and map update threading.
    #[serde(default)]
    pub runtime: WorldRuntimeJsonConfig,
}

/// Non-secret network settings consumed by `bnet-server`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BnetNetworkJsonConfig {
    /// IP address the Battle.net RPC and REST listeners bind to (`BindIP`).
    #[serde(flatten)]
    pub bind: ServerBindConfig,
    /// Battle.net TLS RPC listener port (`BattlenetPort`, default 1119).
    #[serde(default = "default_battlenet_port")]
    #[schemars(range(min = 1, max = 65535))]
    pub battlenet_port: u16,
    /// Battle.net HTTPS REST login listener port (`LoginREST.Port`, default 8081).
    #[serde(default = "default_login_rest_port")]
    #[schemars(range(min = 1, max = 65535))]
    pub login_rest_port: u16,
    /// Realm list refresh interval in seconds (`RealmsStateUpdateDelay`, default 10).
    #[serde(default = "default_realms_state_update_delay_secs")]
    #[schemars(range(min = 0, max = 86_400))]
    pub realms_state_update_delay_secs: u32,
}

impl Default for BnetNetworkJsonConfig {
    fn default() -> Self {
        Self {
            bind: ServerBindConfig::default(),
            battlenet_port: default_battlenet_port(),
            login_rest_port: default_login_rest_port(),
            realms_state_update_delay_secs: default_realms_state_update_delay_secs(),
        }
    }
}

const fn default_battlenet_port() -> u16 {
    1119
}

const fn default_login_rest_port() -> u16 {
    8081
}

const fn default_realms_state_update_delay_secs() -> u32 {
    10
}

/// Typed JSON configuration root for `bnet-server` (non-secret migrated vertical).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BnetServerJsonConfig {
    /// Optional local JSON Schema reference for editor validation and completion.
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    /// Listener bind address, RPC/REST ports, and realm refresh delay.
    #[serde(default)]
    pub network: BnetNetworkJsonConfig,
}

/// Validated typed configuration ready for publication into [`crate::ConfigMgr`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "config", rename_all = "lowercase")]
pub enum ValidatedJsonConfig {
    World(WorldServerJsonConfig),
    Bnet(BnetServerJsonConfig),
}

impl ValidatedJsonConfig {
    /// Flatten validated typed fields into canonical legacy `.conf` key/value pairs
    /// so existing server consumers read the exact validated values.
    #[must_use]
    pub fn to_conf_pairs(&self) -> Vec<(String, String)> {
        match self {
            Self::World(cfg) => vec![
                ("BindIP".to_owned(), cfg.network.bind.bind_ip.clone()),
                (
                    "WorldServerPort".to_owned(),
                    cfg.network.world_server_port.to_string(),
                ),
                (
                    "InstanceServerPort".to_owned(),
                    cfg.network.instance_server_port.to_string(),
                ),
                ("RealmID".to_owned(), cfg.network.realm_id.to_string()),
                (
                    "PlayerLimit".to_owned(),
                    cfg.runtime.player_limit.to_string(),
                ),
                (
                    "PlayerSaveInterval".to_owned(),
                    cfg.runtime.player_save_interval_ms.to_string(),
                ),
                (
                    "MapUpdate.Threads".to_owned(),
                    cfg.runtime.map_update_threads.to_string(),
                ),
            ],
            Self::Bnet(cfg) => vec![
                ("BindIP".to_owned(), cfg.network.bind.bind_ip.clone()),
                (
                    "BattlenetPort".to_owned(),
                    cfg.network.battlenet_port.to_string(),
                ),
                (
                    "LoginREST.Port".to_owned(),
                    cfg.network.login_rest_port.to_string(),
                ),
                (
                    "RealmsStateUpdateDelay".to_owned(),
                    cfg.network.realms_state_update_delay_secs.to_string(),
                ),
            ],
        }
    }
}

/// One secret-free validation diagnostic anchored to an RFC 6901 JSON Pointer path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JsonConfigIssue {
    pub path: String,
    pub message: String,
}

/// Errors produced while loading, merging, or offline-validating typed JSON configuration.
#[derive(Debug, thiserror::Error)]
pub enum JsonConfigError {
    #[error("failed to read JSON configuration file {path}: {message}")]
    Io { path: String, message: String },
    #[error("malformed JSON in {path}: {message}")]
    MalformedJson { path: String, message: String },
    #[error("JSON configuration root in {path} must be a JSON object")]
    RootNotObject { path: String },
    #[error("invalid environment override {env_key} at {path}: {message}")]
    InvalidEnvOverride {
        env_key: String,
        path: String,
        message: String,
    },
    #[error("JSON configuration validation failed with {} error(s)", .0.len())]
    ValidationFailed(Vec<JsonConfigIssue>),
    #[error("internal JSON schema compiler error: {0}")]
    SchemaBuild(String),
    #[error("schema drift detected for {kind:?} at {path}")]
    SchemaDrift { kind: JsonServerKind, path: String },
}

impl JsonConfigError {
    /// Convert any error into deterministic, secret-free machine-readable issues.
    #[must_use]
    pub fn issues(&self) -> Vec<JsonConfigIssue> {
        match self {
            Self::ValidationFailed(issues) => issues.clone(),
            Self::InvalidEnvOverride {
                env_key,
                path,
                message,
            } => vec![JsonConfigIssue {
                path: path.clone(),
                message: format!("{env_key}: {message}"),
            }],
            other => vec![JsonConfigIssue {
                path: "/".to_owned(),
                message: other.to_string(),
            }],
        }
    }
}

fn canonicalize_json_value(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let sorted: BTreeMap<String, Value> = map
                .into_iter()
                .map(|(k, v)| (k, canonicalize_json_value(v)))
                .collect();
            let mut out = Map::with_capacity(sorted.len());
            for (k, v) in sorted {
                out.insert(k, v);
            }
            Value::Object(out)
        }
        Value::Array(items) => {
            Value::Array(items.into_iter().map(canonicalize_json_value).collect())
        }
        scalar => scalar,
    }
}

/// Generate the canonical JSON Schema document for `kind` with deterministic key ordering.
#[must_use]
pub fn json_schema_value(kind: JsonServerKind) -> Value {
    let raw = match kind {
        JsonServerKind::World => serde_json::to_value(schema_for!(WorldServerJsonConfig)),
        JsonServerKind::Bnet => serde_json::to_value(schema_for!(BnetServerJsonConfig)),
    }
    .expect("schemars schema serialization cannot fail");
    canonicalize_json_value(raw)
}

/// Render the deterministic pretty-printed JSON Schema text (with trailing newline).
#[must_use]
pub fn render_deterministic_schema(kind: JsonServerKind) -> String {
    let mut rendered = serde_json::to_string_pretty(&json_schema_value(kind))
        .expect("JSON schema pretty serialization cannot fail");
    rendered.push('\n');
    rendered
}

/// Verify that a checked-in schema directory matches the generated schemas byte-for-byte.
pub fn check_schema_drift(schemas_dir: &Path) -> Result<(), JsonConfigError> {
    for kind in [JsonServerKind::World, JsonServerKind::Bnet] {
        let path = schemas_dir.join(kind.schema_filename());
        let expected = render_deterministic_schema(kind);
        let actual = fs::read_to_string(&path).map_err(|err| JsonConfigError::Io {
            path: path.display().to_string(),
            message: err.to_string(),
        })?;
        if actual != expected {
            return Err(JsonConfigError::SchemaDrift {
                kind,
                path: path.display().to_string(),
            });
        }
    }
    Ok(())
}

/// Infer [`JsonServerKind`] from a configuration filename (`bnet*` -> `Bnet`, otherwise `World`).
#[must_use]
pub fn infer_server_kind_from_path(path: &Path) -> JsonServerKind {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if name.contains("bnet") {
        JsonServerKind::Bnet
    } else {
        JsonServerKind::World
    }
}

fn collect_json_files(dir: &Path) -> Result<Vec<PathBuf>, JsonConfigError> {
    if !dir.exists() || !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut pending = vec![dir.to_path_buf()];
    let mut files = Vec::new();
    while let Some(path) = pending.pop() {
        let entries = fs::read_dir(&path).map_err(|err| JsonConfigError::Io {
            path: path.display().to_string(),
            message: err.to_string(),
        })?;
        for entry in entries {
            let entry = entry.map_err(|err| JsonConfigError::Io {
                path: path.display().to_string(),
                message: err.to_string(),
            })?;
            let entry_path = entry.path();
            let file_type = entry.file_type().map_err(|err| JsonConfigError::Io {
                path: entry_path.display().to_string(),
                message: err.to_string(),
            })?;
            if file_type.is_dir() {
                pending.push(entry_path);
            } else if file_type.is_file()
                && entry_path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
            {
                files.push(entry_path);
            }
        }
    }
    files.sort();
    Ok(files)
}

fn parse_json_object(path: &Path) -> Result<Map<String, Value>, JsonConfigError> {
    let text = fs::read_to_string(path).map_err(|err| JsonConfigError::Io {
        path: path.display().to_string(),
        message: err.to_string(),
    })?;
    let parsed: Value =
        serde_json::from_str(&text).map_err(|err| JsonConfigError::MalformedJson {
            path: path.display().to_string(),
            message: err.to_string(),
        })?;
    match parsed {
        Value::Object(map) => Ok(map),
        _ => Err(JsonConfigError::RootNotObject {
            path: path.display().to_string(),
        }),
    }
}

fn merge_json_maps(base: &mut Map<String, Value>, overlay: Map<String, Value>) {
    for (key, value) in overlay {
        match (base.get_mut(&key), value) {
            (Some(Value::Object(base_obj)), Value::Object(overlay_obj)) => {
                merge_json_maps(base_obj, overlay_obj);
            }
            (_, other) => {
                base.insert(key, other);
            }
        }
    }
}

fn set_nested_field(root: &mut Map<String, Value>, section: &str, field: &str, value: Value) {
    let entry = root
        .entry(section.to_owned())
        .or_insert_with(|| Value::Object(Map::new()));
    if !entry.is_object() {
        *entry = Value::Object(Map::new());
    }
    if let Value::Object(obj) = entry {
        obj.insert(field.to_owned(), value);
    }
}

fn apply_env_overrides<F>(
    kind: JsonServerKind,
    merged: &mut Map<String, Value>,
    mut provider: F,
) -> Result<Vec<String>, JsonConfigError>
where
    F: FnMut(&str) -> Option<String>,
{
    #[derive(Clone, Copy)]
    enum FieldType {
        Str,
        I64,
        U64,
    }
    let mappings: &[(&str, &str, &str, FieldType)] = match kind {
        JsonServerKind::World => &[
            ("BindIP", "network", "bind_ip", FieldType::Str),
            (
                "WorldServerPort",
                "network",
                "world_server_port",
                FieldType::U64,
            ),
            (
                "InstanceServerPort",
                "network",
                "instance_server_port",
                FieldType::U64,
            ),
            ("RealmID", "network", "realm_id", FieldType::U64),
            ("PlayerLimit", "runtime", "player_limit", FieldType::I64),
            (
                "PlayerSaveInterval",
                "runtime",
                "player_save_interval_ms",
                FieldType::U64,
            ),
            (
                "MapUpdate.Threads",
                "runtime",
                "map_update_threads",
                FieldType::U64,
            ),
        ],
        JsonServerKind::Bnet => &[
            ("BindIP", "network", "bind_ip", FieldType::Str),
            ("BattlenetPort", "network", "battlenet_port", FieldType::U64),
            (
                "LoginREST.Port",
                "network",
                "login_rest_port",
                FieldType::U64,
            ),
            (
                "RealmsStateUpdateDelay",
                "network",
                "realms_state_update_delay_secs",
                FieldType::U64,
            ),
        ],
    };

    let mut overridden = Vec::new();
    for &(ini_key, section, field, ty) in mappings {
        let env_key = env_key_for_ini_key(ini_key);
        let Some(raw) = provider(&env_key) else {
            continue;
        };
        let pointer = format!("/{section}/{field}");
        let json_val =
            match ty {
                FieldType::Str => Value::String(raw),
                FieldType::I64 => {
                    let parsed = raw.trim().parse::<i64>().map_err(|_| {
                        JsonConfigError::InvalidEnvOverride {
                            env_key: env_key.clone(),
                            path: pointer.clone(),
                            message: "expected signed integer".to_owned(),
                        }
                    })?;
                    Value::Number(parsed.into())
                }
                FieldType::U64 => {
                    let parsed = raw.trim().parse::<u64>().map_err(|_| {
                        JsonConfigError::InvalidEnvOverride {
                            env_key: env_key.clone(),
                            path: pointer.clone(),
                            message: "expected unsigned integer".to_owned(),
                        }
                    })?;
                    Value::Number(parsed.into())
                }
            };
        set_nested_field(merged, section, field, json_val);
        overridden.push(ini_key.to_owned());
    }
    Ok(overridden)
}

/// Validate a raw JSON value strictly offline against the generated schema for `kind`
/// and deserialize into the canonical typed Rust struct.
pub fn validate_json_value(
    kind: JsonServerKind,
    value: &Value,
) -> Result<ValidatedJsonConfig, JsonConfigError> {
    let schema = json_schema_value(kind);
    let validator = jsonschema::validator_for(&schema)
        .map_err(|err| JsonConfigError::SchemaBuild(err.to_string()))?;

    let mut issues: Vec<JsonConfigIssue> = validator
        .iter_errors(value)
        .map(|err| {
            let raw_path = err.instance_path().as_str();
            let path = if raw_path.is_empty() {
                "/".to_owned()
            } else {
                raw_path.to_owned()
            };
            JsonConfigIssue {
                path,
                message: err.to_string(),
            }
        })
        .collect();

    if !issues.is_empty() {
        issues.sort_by(|a, b| a.path.cmp(&b.path).then_with(|| a.message.cmp(&b.message)));
        return Err(JsonConfigError::ValidationFailed(issues));
    }

    match kind {
        JsonServerKind::World => {
            let parsed: WorldServerJsonConfig =
                serde_json::from_value(value.clone()).map_err(|err| {
                    JsonConfigError::ValidationFailed(vec![JsonConfigIssue {
                        path: "/".to_owned(),
                        message: err.to_string(),
                    }])
                })?;
            Ok(ValidatedJsonConfig::World(parsed))
        }
        JsonServerKind::Bnet => {
            let parsed: BnetServerJsonConfig =
                serde_json::from_value(value.clone()).map_err(|err| {
                    JsonConfigError::ValidationFailed(vec![JsonConfigIssue {
                        path: "/".to_owned(),
                        message: err.to_string(),
                    }])
                })?;
            Ok(ValidatedJsonConfig::Bnet(parsed))
        }
    }
}

/// Load a primary JSON config file, merge deterministic sorted `*.json` overlays
/// from `overlay_dir`, apply `TC_*` environment overrides, validate strictly offline
/// against the bundled JSON Schema, and return the typed config plus [`LoadReport`].
pub fn load_and_validate_json_config_with_env<F>(
    kind: JsonServerKind,
    primary_file: &Path,
    overlay_dir: Option<&Path>,
    env_provider: F,
) -> Result<(ValidatedJsonConfig, LoadReport), JsonConfigError>
where
    F: FnMut(&str) -> Option<String>,
{
    let mut merged = parse_json_object(primary_file)?;
    let mut loaded_files = Vec::new();
    if let Some(dir) = overlay_dir {
        for overlay_path in collect_json_files(dir)? {
            let overlay = parse_json_object(&overlay_path)?;
            merge_json_maps(&mut merged, overlay);
            loaded_files.push(overlay_path.display().to_string());
        }
    }
    let overridden_keys = apply_env_overrides(kind, &mut merged, env_provider)?;
    let validated = validate_json_value(kind, &Value::Object(merged))?;

    Ok((
        validated,
        LoadReport {
            initial_file: primary_file.display().to_string(),
            candidate_index: 0,
            loaded_files,
            overridden_keys,
        },
    ))
}
