// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Workspace-wide ownership audit for `PacketHandlerEntry` registrations.
//!
//! Cargo metadata identifies the reverse closure of production workspace
//! packages that can name `wow-handler`. Their `lib`/`bin` module trees are
//! parsed without evaluating `cfg`; this is source ownership validation, not
//! arbitrary procedural-macro expansion.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use quote::ToTokens;
use serde_json::Value;
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::visit::Visit;
use syn::{Item, ItemMod, Meta, Token};

use crate::module_policy::CapabilityOwner;
use crate::ownership_text::{cfg_is_test_only, strip_inner_cfg_test, strip_shebang};
use crate::registrations::{
    analyze_registration_syntax_outside_handlers, data_module_alias_violations,
    exported_macro_names, handler_capable_macro_definitions, handler_capable_macro_invocations,
    include_macro_bodies, inventory_dependency_packages, inventory_registration_macro_fingerprints,
    registration_alias_violations,
};

mod source_graph;
pub(crate) use self::source_graph::*;

const HANDLER_PACKAGE_NAME: &str = "wow-handler";
const WOW_PROTO_PACKAGE_NAME: &str = "wow-proto";
const WOW_PROTO_GENERATED_INCLUDE_SUFFIXES: &[&str] = &[
    "/bgs.protocol.rs",
    "/bgs.protocol.account.v1.rs",
    "/bgs.protocol.authentication.v1.rs",
    "/bgs.protocol.challenge.v1.rs",
    "/bgs.protocol.connection.v1.rs",
    "/bgs.protocol.game_utilities.v1.rs",
];
const WOW_LOGGING_PACKAGE_NAME: &str = "wow-logging";
const WOW_LOGGING_EXPORTED_MACROS: &[&str] = &[
    "__log_with_filter",
    "log_achievement",
    "log_ai",
    "log_arena",
    "log_battleground",
    "log_chat",
    "log_commands",
    "log_condition",
    "log_database",
    "log_entities",
    "log_guild",
    "log_lfg",
    "log_loading",
    "log_loot",
    "log_maps",
    "log_misc",
    "log_movement",
    "log_network",
    "log_player",
    "log_scripts",
    "log_server",
    "log_spells",
    "log_vehicle",
];
const WOW_SCRIPT_PACKAGE_NAME: &str = "wow-script";
const WOW_SCRIPT_INVENTORY_CALLS: &[&str] = &[
    "inventory::collect!(GivePlayerXpHookLikeCpp);",
    "inventory::collect!(ShutdownHookLikeCpp);",
    "inventory::collect!(StartupHookLikeCpp);",
    r#"inventory::submit! {
        GivePlayerXpHookLikeCpp {
            name: "test_add_seven_xp_like_cpp",
            callback: add_seven_xp_like_cpp,
        }
    };"#,
    r#"inventory::submit! {
        GivePlayerXpHookLikeCpp {
            name: "test_add_three_xp_like_cpp",
            callback: add_three_xp_like_cpp,
        }
    };"#,
    r#"inventory::submit! {
        ShutdownHookLikeCpp {
            name: "test_shutdown_like_cpp",
            callback: record_shutdown_like_cpp,
        }
    };"#,
    r#"inventory::submit! {
        StartupHookLikeCpp {
            name: "test_startup_like_cpp",
            callback: record_startup_like_cpp,
        }
    };"#,
];

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct RegistrationOwnershipReport {
    pub(crate) scanned_packages: usize,
    pub(crate) scanned_files: usize,
    pub(crate) macro_scan_packages: usize,
    pub(crate) macro_scan_files: usize,
    pub(crate) explicit_path_modules: usize,
    pub(crate) package_names: Vec<String>,
}

#[derive(Debug)]
struct PackageAuditScope {
    id: String,
    name: String,
    root: PathBuf,
    production_roots: Vec<PathBuf>,
}

fn pinned_generated_include_bodies() -> Result<Vec<String>, String> {
    let mut bodies = Vec::new();
    for suffix in WOW_PROTO_GENERATED_INCLUDE_SUFFIXES {
        let source = format!("include!(concat!(env!(\"OUT_DIR\"), {suffix:?}));");
        bodies.extend(include_macro_bodies(
            Path::new("<pinned-wow-proto>"),
            &source,
        )?);
    }
    bodies.sort();
    Ok(bodies)
}

fn is_pinned_wow_proto_include_surface(
    scope: &PackageAuditScope,
    source_path: &Path,
    include_bodies: &[String],
) -> Result<bool, String> {
    if scope.name != WOW_PROTO_PACKAGE_NAME {
        return Ok(false);
    }
    let pinned_source = scope
        .root
        .join("src/lib.rs")
        .canonicalize()
        .map_err(|error| format!("cannot resolve pinned wow-proto include source: {error}"))?;
    Ok(source_path == pinned_source && include_bodies == pinned_generated_include_bodies()?)
}

fn is_pinned_wow_logging_source(
    scope: &PackageAuditScope,
    source_path: &Path,
) -> Result<bool, String> {
    if scope.name != WOW_LOGGING_PACKAGE_NAME {
        return Ok(false);
    }
    let pinned_source = scope
        .root
        .join("src/lib.rs")
        .canonicalize()
        .map_err(|error| format!("cannot resolve pinned wow-logging macro source: {error}"))?;
    Ok(source_path == pinned_source)
}

fn pinned_wow_script_inventory_fingerprints() -> Result<Vec<String>, String> {
    let source = WOW_SCRIPT_INVENTORY_CALLS.join("\n");
    inventory_registration_macro_fingerprints(Path::new("<pinned-wow-script>"), &source)
}

fn is_pinned_wow_script_inventory_source(
    scope: &PackageAuditScope,
    source_path: &Path,
) -> Result<bool, String> {
    if scope.name != WOW_SCRIPT_PACKAGE_NAME {
        return Ok(false);
    }
    let pinned_source = scope
        .root
        .join("src/lib.rs")
        .canonicalize()
        .map_err(|error| format!("cannot resolve pinned wow-script inventory source: {error}"))?;
    Ok(source_path == pinned_source)
}

fn required_array<'a>(value: &'a Value, field: &str, owner: &str) -> Result<&'a [Value], String> {
    value
        .get(field)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| format!("cargo metadata {owner} is missing array field {field:?}"))
}

fn required_string<'a>(value: &'a Value, field: &str, owner: &str) -> Result<&'a str, String> {
    value
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("cargo metadata {owner} is missing string field {field:?}"))
}

fn workspace_metadata(repository_root: &Path) -> Result<Value, String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let output = Command::new(cargo)
        .args([
            "metadata",
            "--locked",
            "--all-features",
            "--format-version",
            "1",
        ])
        .current_dir(repository_root)
        .output()
        .map_err(|error| format!("cannot run cargo metadata: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "cargo metadata failed with {}: {}",
            output.status,
            stderr.trim()
        ));
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("cargo metadata returned invalid JSON: {error}"))
}

/// Direct dependency crate aliases relevant to persistence analysis, separated
/// by whether they are available to production code or only to test-capable
/// source. This includes workspace providers and the external persistence
/// providers whose source paths the analyzer recognizes. The alias is the name
/// visible to Rust source (`deps[].name`); the value is the provider package's
/// canonical crate root used by the persistence type registry.
#[derive(Clone, Debug, Default)]
pub(crate) struct WorkspaceDependencyAliases {
    pub(crate) production: BTreeMap<String, BTreeMap<String, String>>,
    pub(crate) test: BTreeMap<String, BTreeMap<String, String>>,
}

pub(crate) fn workspace_dependency_aliases(
    repository_root: &Path,
) -> Result<WorkspaceDependencyAliases, String> {
    let metadata = workspace_metadata(repository_root)?;
    workspace_dependency_aliases_from_metadata(&metadata)
}

pub(crate) fn workspace_dependency_aliases_from_metadata(
    metadata: &Value,
) -> Result<WorkspaceDependencyAliases, String> {
    let workspace_members: BTreeSet<_> = required_array(&metadata, "workspace_members", "root")?
        .iter()
        .map(|member| {
            member
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| "cargo metadata workspace member is not a string".to_owned())
        })
        .collect::<Result<_, _>>()?;
    let packages_by_id: BTreeMap<_, _> = required_array(&metadata, "packages", "root")?
        .iter()
        .map(|package| {
            Ok((
                required_string(package, "id", "package")?.to_owned(),
                required_string(package, "name", "package")?.to_owned(),
            ))
        })
        .collect::<Result<_, String>>()?;
    let resolve = metadata
        .get("resolve")
        .filter(|resolve| !resolve.is_null())
        .ok_or_else(|| "cargo metadata is missing the resolved dependency graph".to_owned())?;
    let mut aliases = WorkspaceDependencyAliases::default();
    for node in required_array(resolve, "nodes", "resolve")? {
        let package_id = required_string(node, "id", "resolve node")?;
        if !workspace_members.contains(package_id) {
            continue;
        }
        let package = packages_by_id
            .get(package_id)
            .ok_or_else(|| format!("workspace package {package_id} is absent from metadata"))?;
        for dependency in required_array(node, "deps", package_id)? {
            let dependency_id = required_string(dependency, "pkg", "resolved dependency")?;
            let provider = packages_by_id.get(dependency_id).ok_or_else(|| {
                format!("workspace dependency {dependency_id} is absent from metadata")
            })?;
            let alias = required_string(dependency, "name", "resolved dependency")?.to_owned();
            let provider_root = provider.replace('-', "_");
            if !workspace_members.contains(dependency_id) && provider_root != "sqlx" {
                continue;
            }
            let dependency_kinds = required_array(dependency, "dep_kinds", "resolved dependency")?;
            let normal = dependency_kinds
                .iter()
                .any(|kind| matches!(kind.get("kind"), Some(Value::Null)));
            let dev = dependency_kinds
                .iter()
                .any(|kind| kind.get("kind").and_then(Value::as_str) == Some("dev"));
            if normal {
                aliases
                    .production
                    .entry(package.clone())
                    .or_default()
                    .insert(alias.clone(), provider_root.clone());
            }
            if normal || dev {
                aliases
                    .test
                    .entry(package.clone())
                    .or_default()
                    .insert(alias, provider_root);
            }
        }
    }
    Ok(aliases)
}

pub(crate) fn registry_capable_package_ids(metadata: &Value) -> Result<BTreeSet<String>, String> {
    let packages = required_array(metadata, "packages", "root")?;
    let workspace_members: BTreeSet<_> = required_array(metadata, "workspace_members", "root")?
        .iter()
        .map(|member| {
            member
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| "cargo metadata workspace member is not a string".to_owned())
        })
        .collect::<Result<_, _>>()?;

    let mut packages_by_id = BTreeMap::new();
    for package in packages {
        let id = required_string(package, "id", "package")?.to_owned();
        if packages_by_id.insert(id.clone(), package).is_some() {
            return Err(format!("cargo metadata contains duplicate package id {id}"));
        }
    }

    let handler_ids: Vec<_> = workspace_members
        .iter()
        .filter(|id| {
            packages_by_id
                .get(*id)
                .and_then(|package| package.get("name"))
                .and_then(Value::as_str)
                == Some(HANDLER_PACKAGE_NAME)
        })
        .cloned()
        .collect();
    let [handler_id] = handler_ids.as_slice() else {
        return Err(format!(
            "expected exactly one workspace package named {HANDLER_PACKAGE_NAME}, found {}",
            handler_ids.len()
        ));
    };

    let resolve = metadata
        .get("resolve")
        .filter(|resolve| !resolve.is_null())
        .ok_or_else(|| "cargo metadata is missing the resolved dependency graph".to_owned())?;
    let mut reverse_normal_dependencies: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for node in required_array(resolve, "nodes", "resolve")? {
        let package_id = required_string(node, "id", "resolve node")?.to_owned();
        for dependency in required_array(node, "deps", &package_id)? {
            let dependency_kinds = required_array(dependency, "dep_kinds", "resolved dependency")?;
            if dependency_kinds.is_empty() {
                return Err(format!(
                    "resolved dependency from {package_id} has no dep_kinds entries"
                ));
            }
            let mut normal_dependency = false;
            for kind in dependency_kinds {
                match kind.get("kind") {
                    Some(Value::Null) => normal_dependency = true,
                    Some(Value::String(kind)) if matches!(kind.as_str(), "dev" | "build") => {}
                    Some(Value::String(kind)) => {
                        return Err(format!(
                            "resolved dependency from {package_id} has unsupported dependency kind \
                             {kind:?}; expected normal, dev, or build"
                        ));
                    }
                    Some(other) => {
                        return Err(format!(
                            "resolved dependency from {package_id} has non-string dependency kind \
                             {other}"
                        ));
                    }
                    None => {
                        return Err(format!(
                            "resolved dependency from {package_id} is missing dep_kinds[].kind"
                        ));
                    }
                }
            }
            if !normal_dependency {
                continue;
            }
            let dependency_id =
                required_string(dependency, "pkg", "resolved dependency")?.to_owned();
            reverse_normal_dependencies
                .entry(dependency_id)
                .or_default()
                .insert(package_id.clone());
        }
    }

    let mut capable = BTreeSet::from([handler_id.clone()]);
    let mut pending = VecDeque::from([handler_id.clone()]);
    while let Some(package_id) = pending.pop_front() {
        for dependent in reverse_normal_dependencies
            .get(&package_id)
            .into_iter()
            .flatten()
        {
            if !workspace_members.contains(dependent) {
                let dependent_name = packages_by_id
                    .get(dependent)
                    .and_then(|package| package.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("<unknown>");
                return Err(format!(
                    "non-workspace package {dependent_name} ({dependent}) is in the normal reverse \
                     dependency closure of {HANDLER_PACKAGE_NAME}; its source cannot be covered by \
                     the workspace ownership audit"
                ));
            }
            if capable.insert(dependent.clone()) {
                pending.push_back(dependent.clone());
            }
        }
    }
    Ok(capable)
}

fn package_audit_scopes(
    metadata: &Value,
    selected_package_ids: &BTreeSet<String>,
) -> Result<Vec<PackageAuditScope>, String> {
    let packages = required_array(metadata, "packages", "root")?;
    let packages_by_id: BTreeMap<_, _> = packages
        .iter()
        .map(|package| {
            Ok((
                required_string(package, "id", "package")?.to_owned(),
                package,
            ))
        })
        .collect::<Result<_, String>>()?;

    let mut scopes = Vec::new();
    for package_id in selected_package_ids {
        let package = packages_by_id
            .get(package_id)
            .ok_or_else(|| format!("selected workspace package {package_id} is absent"))?;
        let name = required_string(package, "name", &package_id)?.to_owned();
        let manifest = PathBuf::from(required_string(package, "manifest_path", &package_id)?);
        let root = manifest
            .parent()
            .ok_or_else(|| format!("manifest has no parent: {}", manifest.display()))?
            .canonicalize()
            .map_err(|error| {
                format!(
                    "cannot resolve package root {}: {error}",
                    manifest.display()
                )
            })?;

        let mut production_roots = BTreeSet::new();
        for target in required_array(package, "targets", &package_id)? {
            let kinds = required_array(target, "kind", "target")?;
            let production = kinds.iter().any(|kind| {
                kind.as_str()
                    .is_some_and(|kind| matches!(kind, "lib" | "bin"))
            });
            if production {
                let source_path = PathBuf::from(required_string(target, "src_path", "target")?);
                production_roots.insert(source_path);
            }
        }
        if production_roots.is_empty() {
            return Err(format!(
                "selected workspace package {name} has no production lib/bin target"
            ));
        }
        scopes.push(PackageAuditScope {
            id: package_id.clone(),
            name,
            root,
            production_roots: production_roots.into_iter().collect(),
        });
    }
    scopes.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(scopes)
}

#[derive(Clone, Debug)]
pub(crate) struct ExplicitPathMount {
    pub(crate) parent: PathBuf,
    pub(crate) child: PathBuf,
    pub(crate) ident: String,
    pub(crate) declared_cfg: Vec<String>,
    pub(crate) declared_test_only: bool,
}

pub(crate) struct PackageSourceGraph {
    pub(crate) mounts: BTreeMap<PathBuf, BTreeSet<SourceMountContext>>,
    pub(crate) explicit_paths: usize,
    pub(crate) sources: BTreeMap<PathBuf, String>,
    pub(crate) explicit_path_mounts: Vec<ExplicitPathMount>,
    pub(crate) file_inner_cfg: BTreeMap<PathBuf, Vec<String>>,
}

#[derive(Default)]
struct SourceGraph {
    mounts: BTreeMap<PathBuf, SourceMount>,
    explicit_path_declarations: BTreeSet<(PathBuf, String, PathBuf)>,
    explicit_path_mounts: Vec<ExplicitPathMount>,
    sources: BTreeMap<PathBuf, String>,
    file_inner_cfg: BTreeMap<PathBuf, Vec<String>>,
    visited_mounts: BTreeSet<(PathBuf, PathBuf, SourceMountContext)>,
    active_sources: Vec<PathBuf>,
}

#[derive(Debug)]
struct SourceMount {
    contexts: BTreeSet<SourceMountContext>,
}

/// One logical mount of a physical source file.
///
/// The handler audit intentionally inspects every cfg branch. Session surface
/// ratchets additionally need to distinguish source that can participate in a
/// non-test production build from exact `cfg(test)`-only source, while still
/// retaining the normalized cfg ancestry in the checked-in baseline.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct SourceMountContext {
    pub(crate) logical_module_path: String,
    pub(crate) cfg: Vec<String>,
    pub(crate) production_possible: bool,
    pub(crate) test_possible: bool,
}

#[derive(Clone, Debug)]
enum CfgExpression {
    Constant(bool),
    Atom(String),
    Not(Box<CfgExpression>),
    All(Vec<CfgExpression>),
    Any(Vec<CfgExpression>),
}

/// The wow-world `test-fixtures` feature (#1241 F4a-P2) is enabled only through
/// dev-dependencies, never in a production build, so it is read like `test`.
fn is_test_fixtures_feature(meta: &Meta) -> bool {
    matches!(meta, Meta::NameValue(name_value) if name_value.path.is_ident("feature")
        && matches!(&name_value.value, syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(value), .. })
            if value.value() == "test-fixtures"))
}

fn cfg_meta_expression(meta: &Meta, test_enabled: bool) -> Result<CfgExpression, String> {
    match meta {
        Meta::Path(path) if path.is_ident("test") => Ok(CfgExpression::Constant(test_enabled)),
        _ if is_test_fixtures_feature(meta) => Ok(CfgExpression::Constant(test_enabled)),
        Meta::Path(_) | Meta::NameValue(_) => {
            Ok(CfgExpression::Atom(meta.to_token_stream().to_string()))
        }
        Meta::List(list) if list.path.is_ident("all") => {
            let items = Punctuated::<Meta, Token![,]>::parse_terminated
                .parse2(list.tokens.clone())
                .map_err(|error| format!("cannot parse cfg(all(...)): {error}"))?;
            Ok(CfgExpression::All(
                items
                    .iter()
                    .map(|meta| cfg_meta_expression(meta, test_enabled))
                    .collect::<Result<_, _>>()?,
            ))
        }
        Meta::List(list) if list.path.is_ident("any") => {
            let items = Punctuated::<Meta, Token![,]>::parse_terminated
                .parse2(list.tokens.clone())
                .map_err(|error| format!("cannot parse cfg(any(...)): {error}"))?;
            Ok(CfgExpression::Any(
                items
                    .iter()
                    .map(|meta| cfg_meta_expression(meta, test_enabled))
                    .collect::<Result<_, _>>()?,
            ))
        }
        Meta::List(list) if list.path.is_ident("not") => {
            let items = Punctuated::<Meta, Token![,]>::parse_terminated
                .parse2(list.tokens.clone())
                .map_err(|error| format!("cannot parse cfg(not(...)): {error}"))?;
            if items.len() != 1 {
                return Err("cfg(not(...)) must contain exactly one predicate".to_owned());
            }
            let item = items.first().expect("one cfg item after length check");
            Ok(CfgExpression::Not(Box::new(cfg_meta_expression(
                item,
                test_enabled,
            )?)))
        }
        Meta::List(_) => Ok(CfgExpression::Atom(meta.to_token_stream().to_string())),
    }
}

fn cfg_attribute_expression(meta: &Meta, test_enabled: bool) -> Result<CfgExpression, String> {
    let Meta::List(list) = meta else {
        return Err("cfg attribute must use list syntax".to_owned());
    };
    let predicate = syn::parse2::<Meta>(list.tokens.clone())
        .map_err(|error| format!("cannot parse cfg predicate: {error}"))?;
    cfg_meta_expression(&predicate, test_enabled)
}

fn cfg_attr_expression(meta: &Meta, test_enabled: bool) -> Result<CfgExpression, String> {
    let Meta::List(list) = meta else {
        return Err("cfg_attr attribute must use list syntax".to_owned());
    };
    let items = Punctuated::<Meta, Token![,]>::parse_terminated
        .parse2(list.tokens.clone())
        .map_err(|error| format!("cannot parse cfg_attr arguments: {error}"))?;
    let mut items = items.iter();
    let predicate = items
        .next()
        .ok_or_else(|| "cfg_attr requires a predicate and at least one attribute".to_owned())?;
    let nested: Vec<_> = items.collect();
    if nested.is_empty() {
        return Err("cfg_attr requires at least one conditional attribute".to_owned());
    }
    let predicate = cfg_meta_expression(predicate, test_enabled)?;
    let effects = nested
        .into_iter()
        .map(|attribute| {
            if attribute.path().is_ident("cfg") {
                cfg_attribute_expression(attribute, test_enabled)
            } else if attribute.path().is_ident("cfg_attr") {
                cfg_attr_expression(attribute, test_enabled)
            } else {
                Ok(CfgExpression::Constant(true))
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(CfgExpression::Any(vec![
        CfgExpression::Not(Box::new(predicate)),
        CfgExpression::All(effects),
    ]))
}

fn cfg_atoms(expression: &CfgExpression, atoms: &mut BTreeSet<String>) {
    match expression {
        CfgExpression::Atom(atom) => {
            atoms.insert(atom.clone());
        }
        CfgExpression::Not(inner) => cfg_atoms(inner, atoms),
        CfgExpression::All(items) | CfgExpression::Any(items) => {
            for item in items {
                cfg_atoms(item, atoms);
            }
        }
        CfgExpression::Constant(_) => {}
    }
}

fn evaluate_cfg(expression: &CfgExpression, assignments: &BTreeMap<String, bool>) -> Option<bool> {
    match expression {
        CfgExpression::Constant(value) => Some(*value),
        CfgExpression::Atom(atom) => assignments.get(atom).copied(),
        CfgExpression::Not(inner) => evaluate_cfg(inner, assignments).map(|value| !value),
        CfgExpression::All(items) => {
            let values: Vec<_> = items
                .iter()
                .map(|item| evaluate_cfg(item, assignments))
                .collect();
            if values.contains(&Some(false)) {
                Some(false)
            } else if values.iter().all(Option::is_some) {
                Some(true)
            } else {
                None
            }
        }
        CfgExpression::Any(items) => {
            let values: Vec<_> = items
                .iter()
                .map(|item| evaluate_cfg(item, assignments))
                .collect();
            if values.contains(&Some(true)) {
                Some(true)
            } else if values.iter().all(Option::is_some) {
                Some(false)
            } else {
                None
            }
        }
    }
}

fn cfg_satisfiable(expression: &CfgExpression) -> bool {
    let mut atoms = BTreeSet::new();
    cfg_atoms(expression, &mut atoms);
    let atoms: Vec<_> = atoms.into_iter().collect();

    fn search(
        expression: &CfgExpression,
        atoms: &[String],
        assignments: &mut BTreeMap<String, bool>,
    ) -> bool {
        match evaluate_cfg(expression, assignments) {
            Some(value) => return value,
            None => {}
        }
        let Some(atom) = atoms.iter().find(|atom| !assignments.contains_key(*atom)) else {
            return false;
        };
        let atom = atom.clone();
        for value in [false, true] {
            assignments.insert(atom.clone(), value);
            if search(expression, atoms, assignments) {
                assignments.remove(&atom);
                return true;
            }
        }
        assignments.remove(&atom);
        false
    }

    search(expression, &atoms, &mut BTreeMap::new())
}

pub(crate) fn normalized_cfg_attributes(attributes: &[syn::Attribute]) -> Vec<String> {
    let mut cfg: Vec<_> = attributes
        .iter()
        .filter(|attribute| {
            attribute.path().is_ident("cfg") || attribute.path().is_ident("cfg_attr")
        })
        .map(|attribute| attribute.meta.to_token_stream().to_string())
        .collect();
    cfg.sort();
    cfg.dedup();
    cfg
}

fn cfg_context_satisfiable(
    parent: &[String],
    attributes: &[syn::Attribute],
    test_enabled: bool,
) -> Result<bool, String> {
    let mut expressions = Vec::new();
    for fingerprint in parent {
        let meta: Meta = syn::parse_str(fingerprint)
            .map_err(|error| format!("cannot parse inherited cfg {fingerprint:?}: {error}"))?;
        if meta.path().is_ident("cfg") {
            expressions.push(cfg_attribute_expression(&meta, test_enabled)?);
        } else if meta.path().is_ident("cfg_attr") {
            expressions.push(cfg_attr_expression(&meta, test_enabled)?);
        } else {
            return Err(format!(
                "unsupported inherited cfg fingerprint {fingerprint:?}"
            ));
        }
    }
    for attribute in attributes {
        if attribute.path().is_ident("cfg") {
            expressions.push(cfg_attribute_expression(&attribute.meta, test_enabled)?);
        } else if attribute.path().is_ident("cfg_attr") {
            expressions.push(cfg_attr_expression(&attribute.meta, test_enabled)?);
        }
    }
    Ok(cfg_satisfiable(&CfgExpression::All(expressions)))
}

pub(crate) fn cfg_context_allows_production(
    parent: &[String],
    attributes: &[syn::Attribute],
) -> Result<bool, String> {
    cfg_context_satisfiable(parent, attributes, false)
}

pub(crate) fn cfg_context_allows_test(
    parent: &[String],
    attributes: &[syn::Attribute],
) -> Result<bool, String> {
    cfg_context_satisfiable(parent, attributes, true)
}

pub(crate) fn extend_cfg_context(parent: &[String], attributes: &[syn::Attribute]) -> Vec<String> {
    let mut cfg = parent.to_vec();
    cfg.extend(normalized_cfg_attributes(attributes));
    cfg.sort();
    cfg.dedup();
    cfg
}

fn merge_cfg_strings(parent: &[String], extra: &[String]) -> Vec<String> {
    let mut cfg = parent.to_vec();
    cfg.extend(extra.iter().cloned());
    cfg.sort();
    cfg.dedup();
    cfg
}

fn meta_controls_presence(meta: &Meta) -> Result<bool, String> {
    if meta.path().is_ident("cfg") {
        return Ok(true);
    }
    if !meta.path().is_ident("cfg_attr") {
        return Ok(false);
    }
    let Meta::List(list) = meta else {
        return Err("cfg_attr attribute must use list syntax".to_owned());
    };
    let items = Punctuated::<Meta, Token![,]>::parse_terminated
        .parse2(list.tokens.clone())
        .map_err(|error| format!("cannot parse cfg_attr arguments: {error}"))?;
    if items.len() < 2 {
        return Err("cfg_attr requires a predicate and at least one attribute".to_owned());
    }
    items.iter().skip(1).try_fold(false, |controls, item| {
        Ok(controls || meta_controls_presence(item)?)
    })
}

/// Whether the inherited fingerprints or new attributes can remove an item
/// from a production build. Inert cfg_attr effects such as lints do not make
/// ownership ambiguous.
pub(crate) fn cfg_context_controls_presence(
    parent: &[String],
    attributes: &[syn::Attribute],
) -> Result<bool, String> {
    for fingerprint in parent {
        let meta: Meta = syn::parse_str(fingerprint)
            .map_err(|error| format!("cannot parse inherited cfg {fingerprint:?}: {error}"))?;
        if meta_controls_presence(&meta)? {
            return Ok(true);
        }
    }
    for attribute in attributes {
        if meta_controls_presence(&attribute.meta)? {
            return Ok(true);
        }
    }
    Ok(false)
}

struct NestedModuleCollector<'ast> {
    modules: Vec<&'ast ItemMod>,
}

impl<'ast> Visit<'ast> for NestedModuleCollector<'ast> {
    fn visit_item_mod(&mut self, module: &'ast ItemMod) {
        self.modules.push(module);
        // Do not recurse here: the graph walker processes inline module bodies
        // with their correct Rust module directory.
    }
}

fn validate_source_file(
    candidate: &Path,
    package_root: &Path,
    context: &str,
) -> Result<PathBuf, String> {
    if candidate
        .extension()
        .is_none_or(|extension| extension != "rs")
    {
        return Err(format!(
            "{context} must reference a .rs file, got {}",
            candidate.display()
        ));
    }
    let metadata = fs::symlink_metadata(candidate)
        .map_err(|error| format!("cannot inspect {context} {}: {error}", candidate.display()))?;
    if metadata.file_type().is_symlink() {
        return Err(format!(
            "{context} must not reference a symlink: {}",
            candidate.display()
        ));
    }
    if !metadata.is_file() {
        return Err(format!(
            "{context} is not a regular file: {}",
            candidate.display()
        ));
    }
    let resolved = candidate
        .canonicalize()
        .map_err(|error| format!("cannot resolve {context} {}: {error}", candidate.display()))?;
    if !resolved.starts_with(package_root) {
        return Err(format!(
            "{context} resolves outside package root {}: {}",
            package_root.display(),
            resolved.display()
        ));
    }
    Ok(resolved)
}

fn explicit_path(attributes: &[syn::Attribute]) -> Result<Option<PathBuf>, String> {
    crate::registrations::path_override(attributes)
}

/// Read a source file with every `#[path]` module spliced back in as an inline
/// module.
///
/// `#[path]` does not change the module tree: `#[path = "x_tests.rs"] mod tests;`
/// declares exactly the module that `mod tests { .. }` would. The analyzers do
/// not see it that way, because each physical file becomes its own unit with its
/// own symbol table, and provenance is resolved from a file's own `use` items.
/// A child that reaches its parent's imports through `use super::*` -- which is
/// real Rust, the child can name an ancestor's private imports -- loses that
/// provenance, because resolving a glob is beyond a syntactic analyzer. Moving a

#[cfg(test)]
#[path = "ownership_gate_tests.rs"]
mod test_fixtures_gate_tests;
