//! BNet Authentication Server — entry point.
//!
//! Handles Battle.net account login via REST (HTTPS) and BNet RPC (TLS).
//! This is a drop-in replacement for the C# BNetServer.

mod legacy_password;
mod realm;
mod rest;
mod rpc;
mod secret_mgr;
mod state;

use anyhow::{Context, Result};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;
use wow_config::{DatabaseInfo, LoadReport};
use wow_database::{LoginDatabase, LoginStatements, build_connection_string_with_ssl_like_cpp};

use crate::state::AppState;
use wow_core::IpLocationStore;

const BNET_CONFIG_CANDIDATES: &[&str] = &[
    "bnetserver.conf",
    "bnetserver.conf.dist",
    "BNetServer.conf",
    "BNetServer.conf.dist",
];
const BNET_CONFIG_DIR: &str = "bnetserver.conf.d";

#[tokio::main]
async fn main() -> Result<()> {
    // Initialize logging
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    wow_logging::install_panic_hook_like_cpp();

    let cli = BnetCliLikeCpp::parse_from(std::env::args().skip(1));
    if cli.show_help {
        print!("{}", bnet_cli_help_like_cpp());
        return Ok(());
    }
    if cli.show_version {
        println!("{}", bnet_full_version_like_cpp());
        return Ok(());
    }

    let config_report = load_bnet_config(&cli)?;
    log_startup_banner_like_cpp(&config_report);
    log_thread_config_like_cpp();
    create_pid_file_from_config_like_cpp()?;

    // Database connection
    let login_info = wow_config::get_database_info_default(
        "Login",
        DatabaseInfo::new("127.0.0.1", 3306, "trinity", "trinity", "auth"),
    );
    log_database_target_like_cpp("login", &login_info);

    let conn_str = build_connection_string_with_ssl_like_cpp(
        &login_info.host,
        &login_info.port_or_socket,
        &login_info.username,
        &login_info.password,
        &login_info.database,
        login_info.ssl,
    );
    let login_db = LoginDatabase::open(&conn_str)
        .await
        .context("Failed to connect to login database")?;

    tracing::info!("Connected to login database");

    let migration_manifest = wow_database::migration::bundled_manifest()?;
    wow_database::migration::validate_runtime_schema(
        login_db.pool(),
        &migration_manifest,
        wow_database::migration::DatabaseKind::Auth,
    )
    .await?;

    let legacy_password_report =
        legacy_password::migrate_legacy_password_hashes_like_cpp(&login_db)
            .await
            .context("Failed to migrate legacy Battle.net password hashes")?;
    if !legacy_password_report.column_present {
        tracing::debug!("Legacy Battle.net sha_pass_hash column not present; skipping migration");
    }
    let secret_report =
        secret_mgr::initialize_secret_mgr_like_cpp(&login_db, secret_mgr::SecretOwner::BnetServer)
            .await
            .context("Failed to initialize SecretMgr for bnetserver")?;
    tracing::debug!(
        totp_master_secret_present = secret_report.totp_master_secret_present,
        transitioned = secret_report.transitioned,
        "SecretMgr initialized for bnetserver"
    );

    // Load TLS certificates — separate configs for REST (HTTPS) and RPC (binary)
    let cert_file = wow_config::get_string_default("CertificatesFile", "./bnetserver.cert.pem");
    let key_file = wow_config::get_string_default("PrivateKeyFile", "./bnetserver.key.pem");
    let key_password = wow_config::get_string_default("PrivateKeyPassword", "");
    let key_password = if key_password.is_empty() {
        None
    } else {
        Some(key_password.as_str())
    };
    let (rest_tls_acceptor, rpc_tls_acceptor) =
        load_tls_acceptors(&cert_file, &key_file, key_password)
            .context("Failed to load TLS certificates")?;
    tracing::info!("TLS certificates loaded");

    // Build shared state
    let bind_ip = wow_config::get_string_default("BindIP", "0.0.0.0");
    let rest_port: u16 = wow_config::get_value("LoginREST.Port").unwrap_or(8081);
    let rpc_port: u16 = wow_config::get_value("BattlenetPort").unwrap_or(1119);
    let external_address = wow_config::get_string_default("LoginREST.ExternalAddress", "127.0.0.1");
    let local_address = wow_config::get_string_default("LoginREST.LocalAddress", "127.0.0.1");
    let rest_addresses =
        resolve_login_rest_addresses_like_cpp(&external_address, &local_address, rest_port).await?;
    tracing::info!(
        external_hostname = %rest_addresses.external_hostname,
        external_address = %rest_addresses.external_address,
        local_hostname = %rest_addresses.local_hostname,
        local_address = %rest_addresses.local_address,
        "LoginREST addresses resolved"
    );
    let ticket_duration: u64 = wow_config::get_value("LoginREST.TicketDuration").unwrap_or(3600);
    let wrong_pass_max: u32 = wow_config::get_value("WrongPass.MaxCount").unwrap_or(0);
    let wrong_pass_ban_time: u32 = wow_config::get_value("WrongPass.BanTime").unwrap_or(600);
    let wrong_pass_ban_type: u32 = wow_config::get_value("WrongPass.BanType").unwrap_or(0);
    let wrong_pass_logging: bool = wow_config::get_value_default("WrongPass.Logging", false);
    let realm_update_delay: u64 = wow_config::get_value("RealmsStateUpdateDelay").unwrap_or(10);
    let ban_check_interval: u64 = wow_config::get_value("BanExpiryCheckInterval").unwrap_or(60);
    let max_ping_time_minutes: u64 = wow_config::get_value("MaxPingTime").unwrap_or(30);
    let ip_location = load_ip_location_from_config_like_cpp();

    let state = Arc::new(AppState::new(
        login_db,
        ip_location,
        rest_addresses.external_hostname,
        rest_addresses.local_hostname,
        rest_port,
        rpc_port,
        ticket_duration,
        wrong_pass_max,
        wrong_pass_ban_time,
        wrong_pass_ban_type,
        wrong_pass_logging,
    ));

    // Initialize realm manager
    realm::init_realm_manager(Arc::clone(&state), realm_update_delay).await?;

    // Start ban expiry timer
    start_ban_expiry_timer(Arc::clone(&state), ban_check_interval);
    start_database_keep_alive_timer(Arc::clone(&state), max_ping_time_minutes);

    // Start REST API server (HTTPS)
    let rest_addr = format!("{bind_ip}:{rest_port}");
    let rest_listener = TcpListener::bind(&rest_addr)
        .await
        .with_context(|| format!("Failed to bind REST on {rest_addr}"))?;
    tracing::info!("REST API (HTTPS) listening on {rest_addr}");

    let rest_drain = rest::RestDrain::new();
    let rest_state = Arc::clone(&state);
    let rest_drain_for_accept = rest_drain.clone();
    let rest_conn_limit = Arc::new(tokio::sync::Semaphore::new(
        rest::MAX_CONCURRENT_REST_CONNECTIONS,
    ));
    let mut rest_handle = tokio::spawn(async move {
        loop {
            match rest_listener.accept().await {
                Ok((stream, addr)) => {
                    let Ok(permit) = Arc::clone(&rest_conn_limit).try_acquire_owned() else {
                        tracing::warn!(
                            "REST: connection limit reached ({}), dropping {addr}",
                            rest::MAX_CONCURRENT_REST_CONNECTIONS
                        );
                        continue;
                    };
                    tracing::debug!("REST: new connection from {addr}");
                    let acceptor = rest_tls_acceptor.clone();
                    let state = Arc::clone(&rest_state);
                    let drain = rest_drain_for_accept.clone();
                    tokio::spawn(async move {
                        let _permit = permit;
                        match state
                            .remote_ip_is_banned_like_cpp(&addr.ip().to_string())
                            .await
                        {
                            Ok(true) => {
                                tracing::debug!("{addr} tried to log in using banned IP");
                                return;
                            }
                            Ok(false) => {}
                            Err(error) => {
                                tracing::warn!(
                                    "Failed to check REST banned IP status for {addr}: {error}"
                                );
                            }
                        }

                        let tls_stream = match tokio::time::timeout(
                            rest::REST_TLS_HANDSHAKE_TIMEOUT,
                            acceptor.accept(stream),
                        )
                        .await
                        {
                            Ok(Ok(s)) => s,
                            Ok(Err(e)) => {
                                tracing::debug!("REST TLS handshake failed from {addr}: {e}");
                                return;
                            }
                            Err(_) => {
                                tracing::debug!("REST TLS handshake timed out from {addr}");
                                return;
                            }
                        };
                        tracing::debug!("REST: TLS established with {addr}");
                        // Use raw HTTP handler — avoids hyper's TLS CloseNotify
                        // that the WoW client doesn't handle correctly.
                        rest::handle_rest_connection(tls_stream, state, addr, drain).await;
                    });
                }
                Err(e) => {
                    tracing::error!("REST accept error: {e}");
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
            }
        }
    });

    // Start BNet RPC listener (TLS)
    let rpc_addr = format!("{bind_ip}:{rpc_port}");
    let rpc_listener = TcpListener::bind(&rpc_addr)
        .await
        .with_context(|| format!("Failed to bind RPC on {rpc_addr}"))?;
    tracing::info!("BNet RPC (TLS) listening on {rpc_addr}");

    let rpc_state = Arc::clone(&state);
    let mut rpc_handle = tokio::spawn(async move {
        rpc::accept_loop(rpc_listener, rpc_state, rpc_tls_acceptor).await;
    });

    tracing::info!("BNet Server ready");

    // Wait for shutdown. A listener task ending is not a graceful shutdown signal:
    // TC treats network initialization/runtime failures as fatal, while signals
    // are the normal path that stops the io_context.
    let shutdown_result = tokio::select! {
        result = &mut rest_handle => listener_task_exit_like_cpp("REST", result),
        result = &mut rpc_handle => listener_task_exit_like_cpp("RPC", result),
        signal = shutdown_signal_like_cpp() => {
            tracing::info!("Shutting down after {signal}...");
            rest_handle.abort();
            rpc_handle.abort();
            rest_drain.begin_shutdown();
            drain_rest_requests_like_cpp(&rest_drain, std::time::Duration::from_secs(5)).await;
            Ok(())
        },
    };

    state.login_db.close().await;
    tracing::info!("BNet Server stopped.");
    shutdown_result
}

async fn drain_rest_requests_like_cpp(drain: &rest::RestDrain, grace: std::time::Duration) {
    if drain.in_flight() == 0 {
        return;
    }

    tracing::info!(
        in_flight_rest_requests = drain.in_flight(),
        grace_ms = grace.as_millis(),
        "Waiting for in-flight REST requests to finish before closing LoginDatabase"
    );

    if tokio::time::timeout(grace, drain.wait_for_idle())
        .await
        .is_err()
    {
        tracing::warn!(
            in_flight_rest_requests = drain.in_flight(),
            "REST shutdown drain grace period expired"
        );
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct BnetCliLikeCpp {
    config_file: PathBuf,
    config_dir: PathBuf,
    show_version: bool,
    show_help: bool,
}

impl BnetCliLikeCpp {
    fn parse_from(args: impl IntoIterator<Item = String>) -> Self {
        let mut cli = Self::default();
        let mut args = args.into_iter();

        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--help" | "-h" => cli.show_help = true,
                "--version" | "-v" => cli.show_version = true,
                "--config" | "-c" => {
                    if let Some(value) = args.next() {
                        cli.config_file = PathBuf::from(value);
                    }
                }
                "--config-dir" | "-cd" => {
                    if let Some(value) = args.next() {
                        cli.config_dir = PathBuf::from(value);
                    }
                }
                _ => {
                    if let Some(value) = arg.strip_prefix("--config=") {
                        cli.config_file = PathBuf::from(value);
                    } else if let Some(value) = arg.strip_prefix("--config-dir=") {
                        cli.config_dir = PathBuf::from(value);
                    }
                }
            }
        }

        cli
    }
}

impl Default for BnetCliLikeCpp {
    fn default() -> Self {
        Self {
            config_file: PathBuf::from(BNET_CONFIG_CANDIDATES[0]),
            config_dir: PathBuf::from(BNET_CONFIG_DIR),
            show_version: false,
            show_help: false,
        }
    }
}

fn bnet_cli_help_like_cpp() -> &'static str {
    "Allowed options:\n  -h [ --help ]                  print usage message\n  -v [ --version ]               print version build info\n  -c [ --config ] <arg>          use <arg> as configuration file\n  -cd [ --config-dir ] <arg>     use <arg> as directory with additional config files\n"
}

fn load_bnet_config(cli: &BnetCliLikeCpp) -> Result<LoadReport> {
    load_bnet_config_from(&cli.config_file, &cli.config_dir)
}

fn load_bnet_config_from(
    config_file: &std::path::Path,
    config_dir: &std::path::Path,
) -> Result<LoadReport> {
    let config_file = config_file.to_string_lossy();
    let config_dir = config_dir.to_string_lossy();
    let fallback_dist = format!("{config_file}.dist");
    let candidates = [config_file.as_ref(), fallback_dist.as_str()];
    let loaded_config = wow_config::load_config_with_fallbacks(&candidates, &config_dir)
        .context("Failed to load bnetserver.conf")?;

    if loaded_config.candidate_index > 0 {
        tracing::warn!(
            config = %loaded_config.initial_file,
            "Using .dist fallback config file"
        );
    }

    Ok(loaded_config)
}

fn log_database_target_like_cpp(kind: &str, info: &DatabaseInfo) {
    tracing::info!(
        database_kind = kind,
        host = %info.host,
        port_or_socket = %info.port_or_socket,
        database = %info.database,
        "Connecting to database"
    );
}

fn log_startup_banner_like_cpp(config_report: &LoadReport) {
    tracing::info!("{}", bnet_full_version_like_cpp());
    tracing::info!(
        config = %config_report.initial_file,
        "Using configuration file"
    );
    for loaded_file in &config_report.loaded_files {
        tracing::info!(config = %loaded_file, "Using additional configuration file");
    }
    for overridden_key in &config_report.overridden_keys {
        tracing::info!(
            key = %overridden_key,
            "Configuration field was overridden with environment variable"
        );
    }
    tracing::info!(
        tls_backend = "rustls",
        rustls = "0.23",
        tokio_rustls = "0.26",
        sqlx = "0.8",
        "Using Rust dependency versions"
    );
}

fn bnet_full_version_like_cpp() -> String {
    let revision = option_env!("GIT_HASH")
        .or(option_env!("VERGEN_GIT_SHA"))
        .unwrap_or("unknown");
    format!(
        "RustyCore BNet Server {} (rev {revision})",
        env!("CARGO_PKG_VERSION")
    )
}

fn log_thread_config_like_cpp() {
    let config = bnet_thread_config_from_values_like_cpp(
        wow_config::get_value("Network.Threads").unwrap_or(1),
        wow_config::get_value("LoginREST.ThreadCount").unwrap_or(1),
    );

    tracing::info!(
        network_threads = config.network_threads,
        login_rest_thread_count = config.login_rest_thread_count,
        applies_to_bnet_acceptors = config.applies_to_bnet_acceptors,
        "BNet thread configuration loaded; Rust uses Tokio's multi-thread runtime and TrinityCore bnetserver does not gate startup on Network.Threads"
    );
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BnetThreadConfigLikeCpp {
    network_threads: i32,
    login_rest_thread_count: i32,
    applies_to_bnet_acceptors: bool,
}

fn bnet_thread_config_from_values_like_cpp(
    network_threads: i32,
    login_rest_thread_count: i32,
) -> BnetThreadConfigLikeCpp {
    BnetThreadConfigLikeCpp {
        network_threads,
        login_rest_thread_count,
        applies_to_bnet_acceptors: false,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LoginRestResolvedAddressesLikeCpp {
    external_hostname: String,
    external_address: Ipv4Addr,
    local_hostname: String,
    local_address: Ipv4Addr,
}

async fn resolve_login_rest_addresses_like_cpp(
    external_hostname: &str,
    local_hostname: &str,
    port: u16,
) -> Result<LoginRestResolvedAddressesLikeCpp> {
    let external_address =
        resolve_login_rest_address_like_cpp("LoginREST.ExternalAddress", external_hostname, port)
            .await?;
    let local_address =
        resolve_login_rest_address_like_cpp("LoginREST.LocalAddress", local_hostname, port).await?;

    Ok(LoginRestResolvedAddressesLikeCpp {
        external_hostname: external_hostname.to_string(),
        external_address,
        local_hostname: local_hostname.to_string(),
        local_address,
    })
}

async fn resolve_login_rest_address_like_cpp(
    config_key: &str,
    hostname: &str,
    port: u16,
) -> Result<Ipv4Addr> {
    let endpoints = tokio::net::lookup_host((hostname, port))
        .await
        .with_context(|| format!("Could not resolve {config_key} {hostname}"))?;
    let address = first_ipv4_address_like_cpp(endpoints)
        .with_context(|| format!("Could not resolve {config_key} {hostname} to an IPv4 address"))?;

    tracing::info!(config_key, hostname, %address, "Resolved LoginREST address");
    Ok(address)
}

fn first_ipv4_address_like_cpp(
    endpoints: impl IntoIterator<Item = SocketAddr>,
) -> Option<Ipv4Addr> {
    endpoints
        .into_iter()
        .find_map(|endpoint| match endpoint.ip() {
            IpAddr::V4(address) => Some(address),
            IpAddr::V6(_) => None,
        })
}

fn listener_task_exit_like_cpp(
    service_name: &str,
    result: std::result::Result<(), tokio::task::JoinError>,
) -> Result<()> {
    match result {
        Ok(()) => anyhow::bail!("{service_name} listener stopped unexpectedly"),
        Err(error) => anyhow::bail!("{service_name} listener task failed: {error}"),
    }
}

fn load_ip_location_from_config_like_cpp() -> IpLocationStore {
    tracing::info!("Loading IP Location Database...");
    let database_file_path = wow_config::get_string_default("IPLocationFile", "");
    if database_file_path.is_empty() {
        return IpLocationStore::default();
    }

    if !std::path::Path::new(&database_file_path).exists() {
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
    tracing::info!(">> Loaded {} ip location entries.", store.len());
    store
}

fn create_pid_file_from_config_like_cpp() -> Result<Option<u32>> {
    let pid_file = wow_config::get_string_default("PidFile", "");
    if pid_file.is_empty() {
        return Ok(None);
    }

    let pid = create_pid_file_like_cpp(&pid_file)
        .with_context(|| format!("Cannot create PID file {pid_file}"))?;
    tracing::info!("Daemon PID: {pid}");
    Ok(Some(pid))
}

fn create_pid_file_like_cpp(path: impl AsRef<std::path::Path>) -> std::io::Result<u32> {
    let pid = std::process::id();
    std::fs::write(path, pid.to_string())?;
    Ok(pid)
}

#[cfg(unix)]
async fn shutdown_signal_like_cpp() -> &'static str {
    let ctrl_c = tokio::signal::ctrl_c();
    tokio::pin!(ctrl_c);

    let mut sigterm = match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
    {
        Ok(signal) => signal,
        Err(error) => {
            tracing::warn!("Failed to install SIGTERM handler: {error}");
            let _ = ctrl_c.await;
            return "SIGINT";
        }
    };

    tokio::select! {
        result = &mut ctrl_c => {
            if let Err(error) = result {
                tracing::warn!("Failed while waiting for SIGINT: {error}");
            }
            "SIGINT"
        }
        _ = sigterm.recv() => "SIGTERM",
    }
}

#[cfg(not(unix))]
async fn shutdown_signal_like_cpp() -> &'static str {
    if let Err(error) = tokio::signal::ctrl_c().await {
        tracing::warn!("Failed while waiting for SIGINT: {error}");
    }
    "SIGINT"
}

/// Load TLS certificates and create two acceptors:
/// - REST acceptor: with ALPN for HTTP/1.1 (HTTPS)
/// - RPC acceptor: without ALPN (raw binary protocol)
fn load_tls_acceptors(
    cert_file_path: &str,
    private_key_file_path: &str,
    private_key_password: Option<&str>,
) -> Result<(TlsAcceptor, TlsAcceptor)> {
    use rustls::ServerConfig;
    use rustls::pki_types::CertificateDer;
    use std::io::BufReader;

    // Load certificates
    let cert_file = std::fs::File::open(cert_file_path)
        .with_context(|| format!("Failed to open {cert_file_path}"))?;
    let mut cert_reader = BufReader::new(cert_file);
    let certs: Vec<CertificateDer<'static>> = rustls_pemfile::certs(&mut cert_reader)
        .collect::<std::result::Result<Vec<_>, _>>()
        .context("Failed to parse certificates")?;

    if certs.is_empty() {
        anyhow::bail!("No certificates found in {cert_file_path}");
    }

    let key = load_private_key_like_cpp(private_key_file_path, private_key_password)?;

    tracing::info!(
        "Loaded {} certificate(s) from {cert_file_path}; private key from {private_key_file_path}",
        certs.len()
    );

    // REST config — TLS 1.2 only, NO ALPN (matching C# SslStream which doesn't set ALPN)
    // (WoW 3.4.3 client expects TLS 1.2; matching C# SslProtocols.Tls12)
    let rest_config = ServerConfig::builder_with_protocol_versions(&[&rustls::version::TLS12])
        .with_no_client_auth()
        .with_single_cert(certs.clone(), key.clone_key())
        .context("Failed to build REST TLS config")?;

    // RPC config — TLS 1.2 only, no ALPN (binary protobuf protocol)
    let rpc_config = ServerConfig::builder_with_protocol_versions(&[&rustls::version::TLS12])
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .context("Failed to build RPC TLS config")?;

    Ok((
        TlsAcceptor::from(Arc::new(rest_config)),
        TlsAcceptor::from(Arc::new(rpc_config)),
    ))
}

fn load_private_key_like_cpp(
    private_key_file_path: &str,
    private_key_password: Option<&str>,
) -> Result<rustls::pki_types::PrivateKeyDer<'static>> {
    use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
    use std::io::BufReader;

    match private_key_password {
        None => {
            let key_file = std::fs::File::open(private_key_file_path)
                .with_context(|| format!("Failed to open {private_key_file_path}"))?;
            let mut key_reader = BufReader::new(key_file);
            rustls_pemfile::private_key(&mut key_reader)
                .context("Failed to parse private key")?
                .ok_or_else(|| anyhow::anyhow!("No private key found in {private_key_file_path}"))
        }
        Some(password) => {
            let pem = std::fs::read_to_string(private_key_file_path)
                .with_context(|| format!("Failed to open {private_key_file_path}"))?;
            let decrypted =
                decrypt_pkcs8_private_key_pem_like_cpp(&pem, password).with_context(|| {
                    format!("Failed to decrypt private key {private_key_file_path}")
                })?;
            Ok(PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(decrypted)))
        }
    }
}

fn decrypt_pkcs8_private_key_pem_like_cpp(pem: &str, password: &str) -> Result<Vec<u8>> {
    use pkcs8::der::Decode;
    use pkcs8::der::pem::PemLabel;

    let (label, doc) = pkcs8::SecretDocument::from_pem(pem)
        .context("Failed to parse encrypted PKCS#8 private key PEM")?;
    if label != pkcs8::EncryptedPrivateKeyInfo::PEM_LABEL {
        anyhow::bail!(
            "PrivateKeyPassword is configured, but the key is '{label}', not an encrypted PKCS#8 private key"
        );
    }

    let encrypted = pkcs8::EncryptedPrivateKeyInfo::from_der(doc.as_bytes())
        .context("Failed to parse encrypted PKCS#8 private key")?;
    let decrypted = encrypted
        .decrypt(password.as_bytes())
        .context("Failed to decrypt encrypted PKCS#8 private key")?;
    Ok(decrypted.as_bytes().to_vec())
}

/// Periodically clean up expired bans.
fn start_ban_expiry_timer(state: Arc<AppState>, interval_secs: u64) {
    let Some(duration) = ban_expiry_interval_duration(interval_secs) else {
        tracing::warn!("BanExpiryCheckInterval is 0; ban expiry timer disabled");
        return;
    };

    tokio::spawn(async move {
        let mut interval = tokio::time::interval(duration);
        loop {
            interval.tick().await;
            let stmt = state.login_db.prepare(LoginStatements::DEL_EXPIRED_IP_BANS);
            if let Err(e) = state.login_db.execute(&stmt).await {
                tracing::warn!("Failed to delete expired IP bans: {e}");
            }
            let stmt = state
                .login_db
                .prepare(LoginStatements::UPD_EXPIRED_ACCOUNT_BANS);
            if let Err(e) = state.login_db.execute(&stmt).await {
                tracing::warn!("Failed to update expired account bans: {e}");
            }
            let stmt = state
                .login_db
                .prepare(LoginStatements::DEL_BNET_EXPIRED_ACCOUNT_BANNED);
            if let Err(e) = state.login_db.execute(&stmt).await {
                tracing::warn!("Failed to delete expired BNet account bans: {e}");
            }
        }
    });
}

fn ban_expiry_interval_duration(interval_secs: u64) -> Option<std::time::Duration> {
    if interval_secs == 0 {
        None
    } else {
        Some(std::time::Duration::from_secs(interval_secs))
    }
}

/// Periodically ping LoginDatabase like TrinityCore's `KeepDatabaseAliveHandler`.
fn start_database_keep_alive_timer(state: Arc<AppState>, interval_minutes: u64) {
    if interval_minutes == 0 {
        tracing::warn!("MaxPingTime is 0; database keep-alive timer disabled");
        return;
    }

    tokio::spawn(async move {
        let mut interval =
            tokio::time::interval(db_keep_alive_interval_duration_like_cpp(interval_minutes));
        loop {
            interval.tick().await;
            tracing::info!("Ping MySQL to keep connection alive");
            if let Err(error) = state.login_db.direct_query("SELECT 1").await {
                tracing::warn!("Failed to keep LoginDatabase alive: {error}");
            }
        }
    });
}

fn db_keep_alive_interval_duration_like_cpp(interval_minutes: u64) -> std::time::Duration {
    std::time::Duration::from_secs(interval_minutes.saturating_mul(60))
}

#[cfg(test)]
#[path = "main/tests/mod.rs"]
mod tests;
