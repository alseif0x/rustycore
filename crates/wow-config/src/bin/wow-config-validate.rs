// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Non-interactive CLI validator and schema-drift checker for typed JSON configs (#260).

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

use serde::Serialize;
use wow_config::{
    JsonConfigIssue, JsonServerKind, check_schema_drift, load_and_validate_json_config_with_env,
    render_deterministic_schema,
};

#[derive(Serialize)]
struct ValidationOutput {
    ok: bool,
    kind: Option<JsonServerKind>,
    initial_file: Option<String>,
    loaded_overlays: Vec<String>,
    overridden_keys: Vec<String>,
    issues: Vec<JsonConfigIssue>,
}

fn print_usage() {
    eprintln!(
        "Usage:\n  wow-config-validate --kind <world|bnet> --config <file> [--config-dir <dir>] [--format <human|json>]\n  wow-config-validate --check-schemas <schemas-dir> [--format <human|json>]\n  wow-config-validate --print-schema <world|bnet>"
    );
}

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let mut kind: Option<JsonServerKind> = None;
    let mut config: Option<PathBuf> = None;
    let mut config_dir: Option<PathBuf> = None;
    let mut check_schemas: Option<PathBuf> = None;
    let mut print_schema: Option<JsonServerKind> = None;
    let mut json_output = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                print_usage();
                return ExitCode::SUCCESS;
            }
            "--kind" => match args.next().as_deref() {
                Some("world") => kind = Some(JsonServerKind::World),
                Some("bnet") => kind = Some(JsonServerKind::Bnet),
                _ => {
                    eprintln!("error: --kind must be 'world' or 'bnet'");
                    return ExitCode::from(2);
                }
            },
            "--config" => match args.next() {
                Some(path) => config = Some(PathBuf::from(path)),
                None => {
                    eprintln!("error: --config requires a path");
                    return ExitCode::from(2);
                }
            },
            "--config-dir" => match args.next() {
                Some(path) => config_dir = Some(PathBuf::from(path)),
                None => {
                    eprintln!("error: --config-dir requires a path");
                    return ExitCode::from(2);
                }
            },
            "--check-schemas" => match args.next() {
                Some(path) => check_schemas = Some(PathBuf::from(path)),
                None => {
                    eprintln!("error: --check-schemas requires a directory path");
                    return ExitCode::from(2);
                }
            },
            "--print-schema" => match args.next().as_deref() {
                Some("world") => print_schema = Some(JsonServerKind::World),
                Some("bnet") => print_schema = Some(JsonServerKind::Bnet),
                _ => {
                    eprintln!("error: --print-schema must be 'world' or 'bnet'");
                    return ExitCode::from(2);
                }
            },
            "--format" => match args.next().as_deref() {
                Some("json") => json_output = true,
                Some("human") => json_output = false,
                _ => {
                    eprintln!("error: --format must be 'human' or 'json'");
                    return ExitCode::from(2);
                }
            },
            unknown => {
                eprintln!("error: unknown argument {unknown:?}");
                print_usage();
                return ExitCode::from(2);
            }
        }
    }

    if let Some(schema_kind) = print_schema {
        print!("{}", render_deterministic_schema(schema_kind));
        return ExitCode::SUCCESS;
    }

    if let Some(schemas_dir) = check_schemas {
        match check_schema_drift(&schemas_dir) {
            Ok(()) => {
                if json_output {
                    let report = ValidationOutput {
                        ok: true,
                        kind: None,
                        initial_file: None,
                        loaded_overlays: Vec::new(),
                        overridden_keys: Vec::new(),
                        issues: Vec::new(),
                    };
                    println!("{}", serde_json::to_string_pretty(&report).unwrap());
                } else {
                    println!(
                        "OK: schemas in {} match generated Rust types",
                        schemas_dir.display()
                    );
                }
                return ExitCode::SUCCESS;
            }
            Err(err) => {
                let issues = err.issues();
                if json_output {
                    let report = ValidationOutput {
                        ok: false,
                        kind: None,
                        initial_file: None,
                        loaded_overlays: Vec::new(),
                        overridden_keys: Vec::new(),
                        issues,
                    };
                    println!("{}", serde_json::to_string_pretty(&report).unwrap());
                } else {
                    eprintln!("FAIL: {err}");
                }
                return ExitCode::FAILURE;
            }
        }
    }

    let (Some(kind), Some(config_path)) = (kind, config) else {
        print_usage();
        return ExitCode::from(2);
    };

    match load_and_validate_json_config_with_env(kind, &config_path, config_dir.as_deref(), |key| {
        env::var_os(key).map(|value| value.to_string_lossy().into_owned())
    }) {
        Ok((_validated, report)) => {
            if json_output {
                let output = ValidationOutput {
                    ok: true,
                    kind: Some(kind),
                    initial_file: Some(report.initial_file),
                    loaded_overlays: report.loaded_files,
                    overridden_keys: report.overridden_keys,
                    issues: Vec::new(),
                };
                println!("{}", serde_json::to_string_pretty(&output).unwrap());
            } else {
                println!(
                    "OK: valid {kind:?} configuration ({}, {} overlays, {} env overrides)",
                    report.initial_file,
                    report.loaded_files.len(),
                    report.overridden_keys.len()
                );
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            let issues = err.issues();
            if json_output {
                let output = ValidationOutput {
                    ok: false,
                    kind: Some(kind),
                    initial_file: Some(config_path.display().to_string()),
                    loaded_overlays: Vec::new(),
                    overridden_keys: Vec::new(),
                    issues,
                };
                println!("{}", serde_json::to_string_pretty(&output).unwrap());
            } else {
                eprintln!("FAIL: {err}");
                for issue in issues {
                    eprintln!("  - {}: {}", issue.path, issue.message);
                }
            }
            ExitCode::FAILURE
        }
    }
}
