// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Secret-free realm endpoint diagnostics for reproducible restarts (#352).
//!
//! Validates `auth.realmlist` (`address`, `localAddress`, `localSubnetMask`,
//! `port`) using the same strict DNS/IP resolution semantics as `world-server`
//! (`session_factory.rs:78-96`) without loopback fallback, guessed addresses,
//! or silent serving of stale records.

use std::net::{IpAddr, Ipv4Addr, ToSocketAddrs};
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::Serialize;
use wow_config::DatabaseInfo;
use wow_database::{Database, LoginStatements, build_connection_string_with_ssl_like_cpp};

use crate::{DEFAULT_CONFIG, EXIT_INCOMPATIBLE, EXIT_OK, EXIT_USAGE};

/// One row read from `auth.realmlist` for endpoint diagnosis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RealmEndpointRow {
    pub(crate) id: u32,
    pub(crate) name: String,
    pub(crate) address: String,
    pub(crate) local_address: String,
    pub(crate) local_subnet_mask: String,
    pub(crate) port: u16,
    pub(crate) flag: u8,
}

/// Resolution result for one configured endpoint host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct EndpointResolutionReport {
    pub(crate) field: &'static str,
    pub(crate) configured: String,
    pub(crate) resolved_ips: Vec<String>,
    pub(crate) ok: bool,
    pub(crate) diagnostic: Option<String>,
}

/// Complete diagnostic report for one realm row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct RealmEndpointReport {
    pub(crate) realm_id: u32,
    pub(crate) name: String,
    pub(crate) port: u16,
    pub(crate) flag: u8,
    pub(crate) compatible: bool,
    pub(crate) external: EndpointResolutionReport,
    pub(crate) local: EndpointResolutionReport,
    pub(crate) subnet_mask_valid: bool,
    pub(crate) warnings: Vec<String>,
    pub(crate) problems: Vec<String>,
}

#[derive(Debug, Serialize)]
struct EndpointsOutput {
    command: &'static str,
    compatible: bool,
    mutated: bool,
    auth_database: String,
    auth_host: String,
    auth_port_or_socket: String,
    realms: Vec<RealmEndpointReport>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct EndpointsCli {
    json: bool,
    config: PathBuf,
    realm_id: Option<u32>,
}

impl EndpointsCli {
    fn parse(args: Vec<String>) -> std::result::Result<Self, String> {
        let mut json = false;
        let mut config = PathBuf::from(DEFAULT_CONFIG);
        let mut realm_id = None;
        let mut index = 0;
        while index < args.len() {
            match args[index].as_str() {
                "--json" => json = true,
                "--config" => {
                    index += 1;
                    let value = args
                        .get(index)
                        .ok_or_else(|| "--config requires a path".to_string())?;
                    config = PathBuf::from(value);
                }
                "--realm-id" => {
                    index += 1;
                    let value = args
                        .get(index)
                        .ok_or_else(|| "--realm-id requires a positive integer".to_string())?;
                    let parsed = value
                        .parse::<u32>()
                        .map_err(|_| format!("invalid --realm-id value: {value}"))?;
                    if parsed == 0 {
                        return Err("--realm-id must be >= 1".to_string());
                    }
                    realm_id = Some(parsed);
                }
                unknown => return Err(format!("unknown endpoints argument: {unknown}")),
            }
            index += 1;
        }
        Ok(Self {
            json,
            config,
            realm_id,
        })
    }
}

/// Resolve a single realm endpoint strictly without inventing a loopback or fallback IP.
pub(crate) fn resolve_realm_endpoint(
    field: &'static str,
    configured: &str,
    port: u16,
) -> EndpointResolutionReport {
    let trimmed = configured.trim();
    if trimmed.is_empty() {
        return EndpointResolutionReport {
            field,
            configured: configured.to_owned(),
            resolved_ips: Vec::new(),
            ok: false,
            diagnostic: Some(format!(
                "{field} is empty; configure a valid DNS name or explicit routable IPv4/IPv6 address in auth.realmlist"
            )),
        };
    }

    if let Ok(ip) = trimmed.parse::<IpAddr>() {
        if ip.is_unspecified() {
            return EndpointResolutionReport {
                field,
                configured: trimmed.to_owned(),
                resolved_ips: vec![ip.to_string()],
                ok: false,
                diagnostic: Some(format!(
                    "{field} is set to unspecified wildcard address {ip}; clients cannot connect to {ip} — set an explicit routable IP or valid DNS record in auth.realmlist"
                )),
            };
        }
        return EndpointResolutionReport {
            field,
            configured: trimmed.to_owned(),
            resolved_ips: vec![ip.to_string()],
            ok: true,
            diagnostic: None,
        };
    }

    let lookup_port = if port == 0 { 8085 } else { port };
    match (trimmed, lookup_port).to_socket_addrs() {
        Ok(addrs) => {
            let mut ips: Vec<String> = addrs.map(|addr| addr.ip().to_string()).collect();
            ips.sort();
            ips.dedup();
            if ips.is_empty() {
                return EndpointResolutionReport {
                    field,
                    configured: trimmed.to_owned(),
                    resolved_ips: Vec::new(),
                    ok: false,
                    diagnostic: Some(format!(
                        "DNS lookup for {field} ({trimmed:?}) returned zero addresses; no loopback fallback is permitted"
                    )),
                };
            }
            if ips
                .iter()
                .all(|raw| raw.parse::<IpAddr>().is_ok_and(|ip| ip.is_unspecified()))
            {
                return EndpointResolutionReport {
                    field,
                    configured: trimmed.to_owned(),
                    resolved_ips: ips,
                    ok: false,
                    diagnostic: Some(format!(
                        "{field} ({trimmed:?}) resolved only to an unspecified wildcard address"
                    )),
                };
            }
            EndpointResolutionReport {
                field,
                configured: trimmed.to_owned(),
                resolved_ips: ips,
                ok: true,
                diagnostic: None,
            }
        }
        Err(err) => EndpointResolutionReport {
            field,
            configured: trimmed.to_owned(),
            resolved_ips: Vec::new(),
            ok: false,
            diagnostic: Some(format!(
                "failed to resolve {field} ({trimmed:?}): {err}; repair DNS or set an explicit routable IP in auth.realmlist (do not rely on undocumented /etc/hosts overrides)"
            )),
        },
    }
}

/// Evaluate one `auth.realmlist` row against RustyCore's strict startup endpoint contract.
pub(crate) fn diagnose_realm_endpoint(row: &RealmEndpointRow) -> RealmEndpointReport {
    let external = resolve_realm_endpoint("address", &row.address, row.port);
    let local = resolve_realm_endpoint("localAddress", &row.local_address, row.port);
    let subnet_mask_valid = row.local_subnet_mask.trim().parse::<Ipv4Addr>().is_ok();

    let mut problems = Vec::new();
    let mut warnings = Vec::new();

    if row.port == 0 {
        problems.push(format!(
            "realm {} ({}) has invalid port 0; set a non-zero TCP port (e.g. 8085)",
            row.id, row.name
        ));
    }
    if let Some(diag) = &external.diagnostic {
        problems.push(diag.clone());
    }
    if let Some(diag) = &local.diagnostic {
        problems.push(diag.clone());
    }
    if !subnet_mask_valid {
        problems.push(format!(
            "localSubnetMask ({:?}) is not a valid IPv4 subnet mask (e.g. 255.255.255.0)",
            row.local_subnet_mask
        ));
    }
    if external.ok
        && external
            .resolved_ips
            .iter()
            .all(|raw| raw.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback()))
    {
        warnings.push(format!(
            "external address {:?} resolves only to loopback ({:?}); suitable for local QA sandbox only, not remote clients",
            row.address, external.resolved_ips
        ));
    }

    RealmEndpointReport {
        realm_id: row.id,
        name: row.name.clone(),
        port: row.port,
        flag: row.flag,
        compatible: problems.is_empty(),
        external,
        local,
        subnet_mask_valid,
        warnings,
        problems,
    }
}

pub(crate) async fn run(args: Vec<String>) -> Result<u8> {
    let cli = match EndpointsCli::parse(args) {
        Ok(cli) => cli,
        Err(message) => {
            eprintln!("{message}");
            return Ok(EXIT_USAGE);
        }
    };

    wow_config::load_config(cli.config.to_string_lossy().as_ref())
        .with_context(|| format!("cannot load database config {}", cli.config.display()))?;
    let info = wow_config::get_database_info_default(
        "Login",
        DatabaseInfo::new("127.0.0.1", 3306, "trinity", "trinity", "auth"),
    );
    let connection = build_connection_string_with_ssl_like_cpp(
        &info.host,
        &info.port_or_socket,
        &info.username,
        &info.password,
        &info.database,
        info.ssl,
    );

    let db = Database::<LoginStatements>::open(&connection)
        .await
        .with_context(|| {
            format!(
                "cannot connect to auth database {} on {}:{}",
                info.database, info.host, info.port_or_socket
            )
        })?;

    let rows: Vec<(u32, String, String, String, String, u16, u8)> =
        if let Some(realm_id) = cli.realm_id {
            sqlx::query_as(
                "SELECT id, name, address, localAddress, localSubnetMask, port, flag
             FROM realmlist
             WHERE id = ?
             ORDER BY id",
            )
            .bind(realm_id)
            .fetch_all(db.pool())
            .await?
        } else {
            sqlx::query_as(
                "SELECT id, name, address, localAddress, localSubnetMask, port, flag
             FROM realmlist
             ORDER BY id",
            )
            .fetch_all(db.pool())
            .await?
        };
    db.close().await;

    let mut realms: Vec<RealmEndpointReport> = rows
        .into_iter()
        .map(
            |(id, name, address, local_address, local_subnet_mask, port, flag)| {
                diagnose_realm_endpoint(&RealmEndpointRow {
                    id,
                    name,
                    address,
                    local_address,
                    local_subnet_mask,
                    port,
                    flag,
                })
            },
        )
        .collect();

    let compatible = if realms.is_empty() {
        false
    } else {
        realms.iter().all(|r| r.compatible)
    };
    if realms.is_empty() {
        realms.push(RealmEndpointReport {
            realm_id: cli.realm_id.unwrap_or(0),
            name: "<missing>".to_owned(),
            port: 0,
            flag: 0,
            compatible: false,
            external: resolve_realm_endpoint("address", "", 0),
            local: resolve_realm_endpoint("localAddress", "", 0),
            subnet_mask_valid: false,
            warnings: Vec::new(),
            problems: vec!["no matching rows found in auth.realmlist".to_owned()],
        });
    }

    let output = EndpointsOutput {
        command: "endpoints",
        compatible,
        mutated: false,
        auth_database: info.database,
        auth_host: info.host,
        auth_port_or_socket: info.port_or_socket,
        realms,
    };

    if cli.json {
        println!("{}", serde_json::to_string_pretty(&output)?);
    } else {
        println!(
            "rustycore-db endpoints: {} (auth={} on {}:{})",
            if output.compatible {
                "compatible"
            } else {
                "action required"
            },
            output.auth_database,
            output.auth_host,
            output.auth_port_or_socket
        );
        for realm in &output.realms {
            println!(
                "  realm {} ({}): port={}, compatible={}, external={:?} -> {:?}, local={:?} -> {:?}",
                realm.realm_id,
                realm.name,
                realm.port,
                realm.compatible,
                realm.external.configured,
                realm.external.resolved_ips,
                realm.local.configured,
                realm.local.resolved_ips
            );
            for warning in &realm.warnings {
                println!("    warning: {warning}");
            }
            for problem in &realm.problems {
                println!("    problem: {problem}");
            }
        }
    }

    Ok(if compatible {
        EXIT_OK
    } else {
        EXIT_INCOMPATIBLE
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_routable_ip_and_valid_mask_pass_without_warnings() {
        let report = diagnose_realm_endpoint(&RealmEndpointRow {
            id: 1,
            name: "Production".to_owned(),
            address: "203.0.113.10".to_owned(),
            local_address: "127.0.0.1".to_owned(),
            local_subnet_mask: "255.255.255.0".to_owned(),
            port: 8085,
            flag: 0,
        });
        assert!(report.compatible);
        assert!(report.problems.is_empty());
        assert!(report.warnings.is_empty());
        assert_eq!(report.external.resolved_ips, vec!["203.0.113.10"]);
        assert_eq!(report.local.resolved_ips, vec!["127.0.0.1"]);
    }

    #[test]
    fn loopback_external_endpoint_passes_with_sandbox_advisory_warning() {
        let report = diagnose_realm_endpoint(&RealmEndpointRow {
            id: 1,
            name: "QA Sandbox".to_owned(),
            address: "127.0.0.1".to_owned(),
            local_address: "127.0.0.1".to_owned(),
            local_subnet_mask: "255.255.255.0".to_owned(),
            port: 16885,
            flag: 0,
        });
        assert!(report.compatible);
        assert_eq!(report.warnings.len(), 1);
    }

    #[test]
    fn rejects_unresolvable_dns_wildcard_ip_bad_mask_and_zero_port_without_fallback() {
        let report = diagnose_realm_endpoint(&RealmEndpointRow {
            id: 2,
            name: "Broken".to_owned(),
            address: "nonexistent.rustycore.invalid".to_owned(),
            local_address: "0.0.0.0".to_owned(),
            local_subnet_mask: "not-a-mask".to_owned(),
            port: 0,
            flag: 0,
        });
        assert!(!report.compatible);
        assert!(!report.external.ok);
        assert!(report.external.resolved_ips.is_empty());
        assert!(!report.local.ok);
        assert!(!report.subnet_mask_valid);
        assert_eq!(report.problems.len(), 4);
    }

    #[test]
    fn cli_parses_endpoints_flags_and_rejects_zero_realm_id() {
        let parsed = EndpointsCli::parse(vec![
            "--config".into(),
            "worldserver.conf".into(),
            "--realm-id".into(),
            "1".into(),
            "--json".into(),
        ])
        .unwrap();
        assert_eq!(parsed.realm_id, Some(1));
        assert!(parsed.json);
        assert!(EndpointsCli::parse(vec!["--realm-id".into(), "0".into()]).is_err());
    }
}
