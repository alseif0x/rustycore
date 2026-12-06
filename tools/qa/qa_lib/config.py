"""Safe parsers for QA sandbox configs and bot `.env.local` without leaking secrets."""

from __future__ import annotations

from dataclasses import dataclass, field
from pathlib import Path
import re

DEFAULT_QA_ETC_DIR = Path("/home/server/trinity-legacy-install/etc")
DEFAULT_QA_BNET_CONF = DEFAULT_QA_ETC_DIR / "qa-bnetserver.conf"
DEFAULT_QA_WORLD_CONF = DEFAULT_QA_ETC_DIR / "qa-worldserver.conf"
DEFAULT_BOT_ENV_LOCAL = Path(__file__).resolve().parents[2] / "wow-test-bot" / ".env.local"

DEFAULT_QA_BNET_RPC_PORT = 16819
DEFAULT_QA_BNET_REST_PORT = 16881
DEFAULT_QA_WORLD_PORT = 16885
DEFAULT_QA_INSTANCE_PORT = 16886

LIVE_PORTS = frozenset({1119, 8081, 8085, 8086})
LIVE_SCHEMAS = frozenset({"auth", "characters", "world", "hotfixes"})

_SENSITIVE_KEY_RE = re.compile(r"(pass|secret|token|key|databaseinfo|db_url)", re.IGNORECASE)


class ConfigError(ValueError):
    """Raised when a sandbox config or env file is invalid or targets live resources."""


@dataclass(frozen=True)
class DatabaseConfig:
    """Parsed TrinityCore `*DatabaseInfo` connection tuple with redacted representation."""

    host: str
    port: int
    user: str
    database: str
    _password: str = field(repr=False, compare=True)

    @property
    def has_password(self) -> bool:
        return bool(self._password)

    def password_secret(self) -> str:
        """Return the raw password for programmatic client connection only (never log)."""
        return self._password

    def redacted_summary(self) -> dict[str, object]:
        return {
            "host": self.host,
            "port": self.port,
            "user": self.user,
            "database": self.database,
            "password": "<REDACTED>" if self._password else "",
        }

    def __str__(self) -> str:
        return f"DatabaseConfig({self.user}@{self.host}:{self.port}/{self.database})"


@dataclass(frozen=True)
class SandboxConfig:
    """Non-secret operational configuration parsed from the QA sandbox `.conf` files."""

    bnet_conf: Path
    world_conf: Path
    bind_ip: str
    bnet_rpc_port: int
    bnet_rest_port: int
    world_port: int
    instance_port: int
    realm_id: int
    logs_dir: str
    data_dir: str
    login_db: DatabaseConfig
    world_db: DatabaseConfig
    character_db: DatabaseConfig
    hotfix_db: DatabaseConfig

    def redacted_summary(self) -> dict[str, object]:
        return {
            "bnet_conf": str(self.bnet_conf),
            "world_conf": str(self.world_conf),
            "bind_ip": self.bind_ip,
            "bnet_rpc_port": self.bnet_rpc_port,
            "bnet_rest_port": self.bnet_rest_port,
            "world_port": self.world_port,
            "instance_port": self.instance_port,
            "realm_id": self.realm_id,
            "logs_dir": self.logs_dir,
            "data_dir": self.data_dir,
            "databases": {
                "login": self.login_db.database,
                "world": self.world_db.database,
                "characters": self.character_db.database,
                "hotfixes": self.hotfix_db.database,
            },
        }


def validate_sandbox_port(port: int, label: str = "port") -> int:
    """Validate a TCP port is in 1..=65535 and is NOT a live RustyCore port."""
    if not isinstance(port, int) or isinstance(port, bool) or not (1 <= port <= 65535):
        raise ConfigError(f"{label} must be an integer in 1..=65535, got {port!r}")
    if port in LIVE_PORTS:
        raise ConfigError(f"refusing to use live port {port} for {label}")
    return port


def validate_sandbox_schema(schema: str, label: str = "schema") -> str:
    """Validate a MariaDB schema name is a sandbox schema (`qa_*` or `rc*`), never live."""
    cleaned = schema.strip()
    if not cleaned or not re.fullmatch(r"[A-Za-z0-9_]+", cleaned):
        raise ConfigError(f"invalid {label} name: {schema!r}")
    if cleaned.lower() in LIVE_SCHEMAS or not (
        cleaned.startswith("qa_") or cleaned.startswith("rc")
    ):
        raise ConfigError(f"refusing to target non-QA {label} schema: {cleaned!r}")
    return cleaned


def validate_sandbox_exec_path(path: Path, label: str = "executable") -> Path:
    """Refuse executables located under `target/deploy/live`."""
    resolved = path.expanduser()
    parts = resolved.parts
    for i in range(len(parts) - 2):
        if parts[i : i + 3] == ("target", "deploy", "live"):
            raise ConfigError(f"refusing to use live deployment {label}: {path}")
    return resolved


def parse_trinity_conf(path: Path) -> dict[str, str]:
    """Parse a TrinityCore `.conf` file into `{key: value}` without printing secrets."""
    if not path.is_file():
        raise ConfigError(f"config file does not exist: {path}")
    values: dict[str, str] = {}
    for raw_line in path.read_text(encoding="utf-8", errors="replace").splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#"):
            continue
        if "=" not in line:
            continue
        key, raw_val = line.split("=", 1)
        key = key.strip()
        val = raw_val.strip()
        if len(val) >= 2 and val[0] == val[-1] and val[0] in ('"', "'"):
            val = val[1:-1]
        elif "#" in val:
            val = val.split("#", 1)[0].strip()
        values[key] = val
    return values


def parse_database_info(raw: str, *, key_name: str = "DatabaseInfo") -> DatabaseConfig:
    """Parse TrinityCore `host;port;user;password;database` without leaking credentials."""
    cleaned = raw.strip()
    if len(cleaned) >= 2 and cleaned[0] == cleaned[-1] and cleaned[0] in ('"', "'"):
        cleaned = cleaned[1:-1]
    parts = cleaned.split(";")
    if len(parts) < 5:
        raise ConfigError(
            f"{key_name} has invalid format (expected at least 5 ';'-separated fields)"
        )
    host = parts[0].strip()
    port_raw = parts[1].strip()
    user = parts[2].strip()
    password = parts[3]
    database = parts[4].strip()
    try:
        port = int(port_raw)
    except ValueError as exc:
        raise ConfigError(f"{key_name} has invalid port {port_raw!r}") from exc
    if not host or not user or not database or not (1 <= port <= 65535):
        raise ConfigError(f"{key_name} has empty host/user/database or out-of-range port")
    return DatabaseConfig(
        host=host,
        port=port,
        user=user,
        database=database,
        _password=password,
    )


def _require_int(conf: dict[str, str], key: str, default: int) -> int:
    raw = conf.get(key)
    if raw is None or raw == "":
        return default
    try:
        return int(raw)
    except ValueError as exc:
        raise ConfigError(f"config key {key} must be an integer, got {raw!r}") from exc


def load_sandbox_config(
    bnet_conf: Path = DEFAULT_QA_BNET_CONF,
    world_conf: Path = DEFAULT_QA_WORLD_CONF,
) -> SandboxConfig:
    """Load and validate both QA sandbox `.conf` files against live-safety guards."""
    bnet = parse_trinity_conf(bnet_conf)
    world = parse_trinity_conf(world_conf)

    bnet_rpc_port = validate_sandbox_port(
        _require_int(bnet, "BattlenetPort", DEFAULT_QA_BNET_RPC_PORT), "BattlenetPort"
    )
    bnet_rest_port = validate_sandbox_port(
        _require_int(bnet, "LoginREST.Port", DEFAULT_QA_BNET_REST_PORT), "LoginREST.Port"
    )
    world_port = validate_sandbox_port(
        _require_int(world, "WorldServerPort", DEFAULT_QA_WORLD_PORT), "WorldServerPort"
    )
    instance_port = validate_sandbox_port(
        _require_int(world, "InstanceServerPort", DEFAULT_QA_INSTANCE_PORT), "InstanceServerPort"
    )
    realm_id = _require_int(world, "RealmID", 1)
    if realm_id <= 0:
        raise ConfigError(f"RealmID must be positive, got {realm_id}")

    for required_key in (
        "LoginDatabaseInfo",
        "WorldDatabaseInfo",
        "CharacterDatabaseInfo",
        "HotfixDatabaseInfo",
    ):
        if required_key not in world:
            raise ConfigError(f"{world_conf} missing required key {required_key}")

    login_db = parse_database_info(world["LoginDatabaseInfo"], key_name="LoginDatabaseInfo")
    world_db = parse_database_info(world["WorldDatabaseInfo"], key_name="WorldDatabaseInfo")
    character_db = parse_database_info(
        world["CharacterDatabaseInfo"], key_name="CharacterDatabaseInfo"
    )
    hotfix_db = parse_database_info(world["HotfixDatabaseInfo"], key_name="HotfixDatabaseInfo")

    validate_sandbox_schema(login_db.database, "LoginDatabaseInfo")
    validate_sandbox_schema(world_db.database, "WorldDatabaseInfo")
    validate_sandbox_schema(character_db.database, "CharacterDatabaseInfo")
    validate_sandbox_schema(hotfix_db.database, "HotfixDatabaseInfo")

    if "LoginDatabaseInfo" in bnet:
        bnet_login = parse_database_info(bnet["LoginDatabaseInfo"], key_name="bnet LoginDatabaseInfo")
        validate_sandbox_schema(bnet_login.database, "bnet LoginDatabaseInfo")
        if bnet_login.database != login_db.database:
            raise ConfigError(
                f"bnet LoginDatabaseInfo schema {bnet_login.database!r} disagrees with "
                f"world LoginDatabaseInfo schema {login_db.database!r}"
            )

    bind_ip = world.get("BindIP") or bnet.get("BindIP") or "127.0.0.1"
    return SandboxConfig(
        bnet_conf=bnet_conf,
        world_conf=world_conf,
        bind_ip=bind_ip,
        bnet_rpc_port=bnet_rpc_port,
        bnet_rest_port=bnet_rest_port,
        world_port=world_port,
        instance_port=instance_port,
        realm_id=realm_id,
        logs_dir=world.get("LogsDir", "/tmp/rustycore-qa-sandbox-logs"),
        data_dir=world.get("DataDir", ""),
        login_db=login_db,
        world_db=world_db,
        character_db=character_db,
        hotfix_db=hotfix_db,
    )


def parse_env_file(path: Path) -> dict[str, str]:
    """Parse a dotenv-style file (`.env.local`) without executing shell code."""
    if not path.is_file():
        raise ConfigError(f"env file does not exist: {path}")
    values: dict[str, str] = {}
    for line_no, raw_line in enumerate(
        path.read_text(encoding="utf-8", errors="replace").splitlines(), start=1
    ):
        line = raw_line.strip()
        if not line or line.startswith("#"):
            continue
        if line.startswith("export "):
            line = line[len("export ") :].strip()
        if "=" not in line:
            raise ConfigError(f"malformed env entry at {path.name}:{line_no}")
        key, raw_val = line.split("=", 1)
        key = key.strip()
        if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", key):
            raise ConfigError(f"invalid env key {key!r} at {path.name}:{line_no}")
        val = raw_val.strip()
        if len(val) >= 2 and val[0] == val[-1] and val[0] in ('"', "'"):
            val = val[1:-1]
        values[key] = val
    return values


def redact_mapping(mapping: dict[str, str]) -> dict[str, str]:
    """Return a copy with any password/secret/DB-URL values redacted."""
    return {
        k: ("<REDACTED>" if _SENSITIVE_KEY_RE.search(k) else v)
        for k, v in mapping.items()
    }


def account_password_env_key(account: str) -> str:
    """Return the per-account password env var name used by `wow-test-bot`."""
    suffix = "".join(ch.upper() if ch.isalnum() else "_" for ch in account)
    return f"WOW_BOT_PASSWORD_{suffix}"
