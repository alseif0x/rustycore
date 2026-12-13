use super::*;

/// `mod tests` out of its parent then silently deletes rows from the very
/// inventories that exist to notice deletions: 29 of 71 bridge rows and 1,261 of
/// 23,404 persistence rows vanished this way.
///
/// Splicing removes the indirection before anything is analyzed, so the audit
/// sees the module tree the compiler sees and the extraction is invisible to
/// every ratchet at once, rather than each analyzer needing its own repair.
/// Which (file, logical module path, cfg) tuples are reached through a `#[path]`.
///
/// Computed directly from the already-walked [`PackageSourceGraph`] so callers
/// never re-read or re-parse parent or child files.
pub(crate) fn spliced_child_contexts_from_graph(
    graph: &PackageSourceGraph,
) -> BTreeSet<(PathBuf, String, Vec<String>)> {
    let mut spliced = BTreeSet::new();
    for edge in &graph.explicit_path_mounts {
        let Some(parent_contexts) = graph.mounts.get(&edge.parent) else {
            continue;
        };
        let child_inner = graph
            .file_inner_cfg
            .get(&edge.child)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        for parent_context in parent_contexts {
            let declared = merge_cfg_strings(&parent_context.cfg, &edge.declared_cfg);
            spliced.insert((
                edge.child.clone(),
                format!("{}::{}", parent_context.logical_module_path, edge.ident),
                merge_cfg_strings(&declared, child_inner),
            ));
        }
    }
    spliced
}

pub(crate) fn read_spliced_source(
    source_path: &Path,
    package_root: &Path,
) -> Result<String, String> {
    read_spliced_source_at_depth(source_path, package_root, 0)
}

/// `#[path]` chains are not expected to nest, but a bound keeps a cycle from
/// becoming a stack overflow; `walk_source_file` reports the cycle properly.
const MAX_PATH_MODULE_DEPTH: usize = 8;

fn read_spliced_source_at_depth(
    source_path: &Path,
    package_root: &Path,
    depth: usize,
) -> Result<String, String> {
    let source = fs::read_to_string(source_path)
        .map_err(|error| format!("cannot read {}: {error}", source_path.display()))?;
    if depth > MAX_PATH_MODULE_DEPTH {
        return Err(format!(
            "#[path] module nesting deeper than {MAX_PATH_MODULE_DEPTH} while splicing {}",
            source_path.display()
        ));
    }
    // Fast path: a file without both `path` and `mod` tokens cannot contain a
    // `#[path = "..."] mod name;` declaration to splice.
    if !source.contains("path") || !source.contains("mod") {
        return Ok(source);
    }

    let syntax = syn::parse_file(&source)
        .map_err(|error| format!("cannot parse {}: {error}", source_path.display()))?;

    // Collected first and applied last-to-first so earlier byte ranges stay valid.
    let mut replacements: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    for item in &syntax.items {
        let Item::Mod(module) = item else { continue };
        if module.content.is_some() {
            continue;
        }
        let Some(relative) = explicit_path(&module.attrs)? else {
            continue;
        };
        let child_path = source_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(&relative);
        let context = format!(
            "#[path] module {} declared in {}",
            module.ident,
            source_path.display()
        );
        let resolved = validate_source_file(&child_path, package_root, &context)?;
        let child = read_spliced_source_at_depth(&resolved, package_root, depth + 1)?;
        let child = strip_shebang(&child);
        let body = strip_inner_cfg_test(&child, &module.attrs, &resolved)?;

        // The declaration is rebuilt by slicing the original bytes rather than by
        // re-emitting the parsed tokens: `to_token_stream().to_string()` would
        // print `# [cfg (test)]`, which parses the same but no longer matches
        // what the file says, and this text is what every later audit reads.
        let item_range = item.span().byte_range();
        let item_text = &source[item_range.clone()];
        let attribute_range = module
            .attrs
            .iter()
            .find(|attribute| attribute.path().is_ident("path"))
            .map(|attribute| attribute.span().byte_range())
            .ok_or_else(|| format!("lost the #[path] attribute of module {}", module.ident))?;
        let mut declaration = String::with_capacity(item_text.len());
        declaration.push_str(&item_text[..attribute_range.start - item_range.start]);
        // The attribute occupied its own line, so splicing its range out leaves
        // the newline that followed it and the module's remaining attributes end
        // up separated from the declaration they apply to.
        declaration.push_str(
            item_text[attribute_range.end - item_range.start..].trim_start_matches(['\n', '\r']),
        );
        let declaration = declaration
            .trim_end()
            .strip_suffix(';')
            .ok_or_else(|| {
                format!(
                    "#[path] module {} in {} is not a `mod name;` declaration",
                    module.ident,
                    source_path.display()
                )
            })?
            .trim_end()
            .to_owned();
        replacements.push((item_range, format!("{declaration} {{\n{body}\n}}")));
    }

    if replacements.is_empty() {
        return Ok(source);
    }
    replacements.sort_by_key(|(range, _)| range.start);
    let mut spliced = source;
    for (range, text) in replacements.into_iter().rev() {
        spliced.replace_range(range, &text);
    }
    Ok(spliced)
}

fn resolve_module_source(
    module: &ItemMod,
    source_path: &Path,
    module_directory: &Path,
    package_root: &Path,
    graph: &mut SourceGraph,
) -> Result<(PathBuf, PathBuf), String> {
    if let Some(path) = explicit_path(&module.attrs)? {
        graph.explicit_path_declarations.insert((
            source_path.to_owned(),
            module.ident.to_string(),
            path.clone(),
        ));
        let candidate = source_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(path);
        let context = format!(
            "#[path] module {} declared in {}",
            module.ident,
            source_path.display()
        );
        let resolved = validate_source_file(&candidate, package_root, &context)?;
        let declared_cfg = normalized_cfg_attributes(&module.attrs);
        let declared_test_only = declared_cfg.iter().any(|cfg| cfg_is_test_only(cfg));
        graph.explicit_path_mounts.push(ExplicitPathMount {
            parent: source_path.to_owned(),
            child: resolved.clone(),
            ident: module.ident.to_string(),
            declared_cfg,
            declared_test_only,
        });
        // An explicit file mount owns its containing directory, regardless of
        // its filename. Adding the file stem here selects a different source
        // tree from rustc for implicit descendants.
        let child_directory = resolved
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_owned();
        return Ok((resolved, child_directory));
    }

    let module_name = module.ident.to_string();
    let flat = module_directory.join(format!("{module_name}.rs"));
    let nested = module_directory.join(&module_name).join("mod.rs");
    let flat_exists = flat.exists();
    let nested_exists = nested.exists();
    let candidate = match (flat_exists, nested_exists) {
        (true, false) => flat,
        (false, true) => nested,
        (false, false) => {
            return Err(format!(
                "cannot resolve module {module_name} declared in {}",
                source_path.display()
            ));
        }
        (true, true) => {
            return Err(format!(
                "ambiguous module {module_name} declared in {}: both {} and {} exist",
                source_path.display(),
                flat.display(),
                nested.display()
            ));
        }
    };
    let context = format!("module {module_name} declared in {}", source_path.display());
    let resolved = validate_source_file(&candidate, package_root, &context)?;
    Ok((resolved, module_directory.join(module_name)))
}

fn walk_module(
    module: &ItemMod,
    source_path: &Path,
    module_directory: &Path,
    logical_module_path: &str,
    cfg: &[String],
    production_possible: bool,
    test_possible: bool,
    inside_inline_module: bool,
    package_root: &Path,
    graph: &mut SourceGraph,
) -> Result<(), String> {
    let child_logical_path = format!("{logical_module_path}::{}", module.ident);
    let child_cfg = extend_cfg_context(cfg, &module.attrs);
    let child_context_possible =
        cfg_context_allows_production(&child_cfg, &[]).map_err(|error| {
            format!(
                "cannot evaluate cfg on module {} in {}: {error}",
                module.ident,
                source_path.display()
            )
        })?;
    let child_production_possible = production_possible && child_context_possible;
    let child_test_context_possible =
        cfg_context_allows_test(&child_cfg, &[]).map_err(|error| {
            format!(
                "cannot evaluate test cfg on module {} in {}: {error}",
                module.ident,
                source_path.display()
            )
        })?;
    let child_test_possible = test_possible && child_test_context_possible;
    if let Some((_, inline_items)) = &module.content {
        if explicit_path(&module.attrs)?.is_some() {
            return Err(format!(
                "inline module {} in {} must not use #[path]; move the module to a separate .rs \
                 file before using an explicit path",
                module.ident,
                source_path.display()
            ));
        }
        return walk_items(
            inline_items,
            source_path,
            &module_directory.join(module.ident.to_string()),
            &child_logical_path,
            &child_cfg,
            child_production_possible,
            child_test_possible,
            true,
            package_root,
            graph,
        );
    }

    if inside_inline_module && explicit_path(&module.attrs)?.is_some() {
        return Err(format!(
            "#[path] module {} in {} is declared inside an inline module; this closed audit \
             grammar permits #[path] only in file modules",
            module.ident,
            source_path.display()
        ));
    }
    let (child_source, child_directory) =
        resolve_module_source(module, source_path, module_directory, package_root, graph)?;
    walk_source_file(
        &child_source,
        &child_directory,
        &child_logical_path,
        &child_cfg,
        child_production_possible,
        child_test_possible,
        package_root,
        graph,
    )
}

fn walk_items(
    items: &[Item],
    source_path: &Path,
    module_directory: &Path,
    logical_module_path: &str,
    cfg: &[String],
    production_possible: bool,
    test_possible: bool,
    inside_inline_module: bool,
    package_root: &Path,
    graph: &mut SourceGraph,
) -> Result<(), String> {
    for item in items {
        if let Item::Mod(module) = item {
            walk_module(
                module,
                source_path,
                module_directory,
                logical_module_path,
                cfg,
                production_possible,
                test_possible,
                inside_inline_module,
                package_root,
                graph,
            )?;
            continue;
        }
        let mut nested = NestedModuleCollector {
            modules: Vec::new(),
        };
        nested.visit_item(item);
        if let Some(module) = nested.modules.first() {
            return Err(format!(
                "module {} in {} is declared inside a block/item body; production module \
                 declarations must be module-level so the registration owner and source audit \
                 traverse the same grammar",
                module.ident,
                source_path.display()
            ));
        }
    }
    Ok(())
}

fn walk_source_file(
    source_path: &Path,
    module_directory: &Path,
    logical_module_path: &str,
    inherited_cfg: &[String],
    inherited_production_possible: bool,
    inherited_test_possible: bool,
    package_root: &Path,
    graph: &mut SourceGraph,
) -> Result<(), String> {
    let resolved = validate_source_file(source_path, package_root, "production module source")?;
    if graph.active_sources.contains(&resolved) {
        return Err(format!(
            "recursive Rust module source while mounting {} as {logical_module_path}",
            resolved.display()
        ));
    }
    let source = if let Some(cached) = graph.sources.get(&resolved) {
        cached.clone()
    } else {
        let raw = fs::read_to_string(&resolved)
            .map_err(|error| format!("cannot read {}: {error}", resolved.display()))?;
        graph.sources.insert(resolved.clone(), raw.clone());
        raw
    };
    let syntax = syn::parse_file(&source)
        .map_err(|error| format!("cannot parse {}: {error}", resolved.display()))?;
    graph
        .file_inner_cfg
        .entry(resolved.clone())
        .or_insert_with(|| normalized_cfg_attributes(&syntax.attrs));
    let cfg = extend_cfg_context(inherited_cfg, &syntax.attrs);
    let source_context_possible = cfg_context_allows_production(&cfg, &[])
        .map_err(|error| format!("cannot evaluate cfg in {}: {error}", resolved.display()))?;
    let production_possible = inherited_production_possible && source_context_possible;
    let test_context_possible = cfg_context_allows_test(&cfg, &[]).map_err(|error| {
        format!(
            "cannot evaluate test cfg in {}: {error}",
            resolved.display()
        )
    })?;
    let test_possible = inherited_test_possible && test_context_possible;
    let context = SourceMountContext {
        logical_module_path: logical_module_path.to_owned(),
        cfg,
        production_possible,
        test_possible,
    };
    if let Some(previous_mount) = graph.mounts.get_mut(&resolved) {
        // One physical file can have ordinary and explicit mounts, each with
        // its own child directory. Preserve and traverse both logical contexts.
        previous_mount.contexts.insert(context.clone());
    } else {
        graph.mounts.insert(
            resolved.clone(),
            SourceMount {
                contexts: BTreeSet::from([context.clone()]),
            },
        );
    }
    if !graph.visited_mounts.insert((
        resolved.clone(),
        module_directory.to_owned(),
        context.clone(),
    )) {
        return Ok(());
    }

    graph.active_sources.push(resolved.clone());
    let result = walk_items(
        &syntax.items,
        &resolved,
        module_directory,
        logical_module_path,
        &context.cfg,
        context.production_possible,
        context.test_possible,
        false,
        package_root,
        graph,
    );
    let active_source = graph
        .active_sources
        .pop()
        .expect("source graph active stack is non-empty");
    debug_assert_eq!(active_source, resolved);
    result
}

pub(crate) fn audit_package_source_graph_details(
    package_root: &Path,
    production_roots: &[PathBuf],
) -> Result<PackageSourceGraph, String> {
    let package_root = package_root.canonicalize().map_err(|error| {
        format!(
            "cannot resolve package root {}: {error}",
            package_root.display()
        )
    })?;
    let mut graph = SourceGraph::default();
    for production_root in production_roots {
        let root_parent = production_root.parent().ok_or_else(|| {
            format!(
                "production target source has no parent: {}",
                production_root.display()
            )
        })?;
        walk_source_file(
            production_root,
            root_parent,
            "crate",
            &[],
            true,
            true,
            &package_root,
            &mut graph,
        )?;
    }
    Ok(PackageSourceGraph {
        mounts: graph
            .mounts
            .into_iter()
            .map(|(source, mount)| (source, mount.contexts))
            .collect(),
        explicit_paths: graph.explicit_path_declarations.len(),
        sources: graph.sources,
        explicit_path_mounts: graph.explicit_path_mounts,
        file_inner_cfg: graph.file_inner_cfg,
    })
}

pub(crate) fn audit_package_source_mounts(
    package_root: &Path,
    production_roots: &[PathBuf],
) -> Result<(BTreeMap<PathBuf, BTreeSet<SourceMountContext>>, usize), String> {
    let details = audit_package_source_graph_details(package_root, production_roots)?;
    Ok((details.mounts, details.explicit_paths))
}

/// The logical mounts of every source, and which of them are reachable in
/// production with no `cfg` on the way down.
///
/// The collector needs the second answer. Before #359 it had to *be* the crate
/// root, which made a conditional parent impossible by construction; owning it
/// by module path instead lost that for free, so the mount chain is now checked
/// explicitly (#363).
type AuditedSourceGraph = (
    BTreeMap<PathBuf, BTreeSet<String>>,
    usize,
    BTreeSet<PathBuf>,
    BTreeSet<PathBuf>,
);

pub(crate) fn audit_package_source_graph(
    package_root: &Path,
    production_roots: &[PathBuf],
) -> Result<AuditedSourceGraph, String> {
    let (mounts, explicit_paths) = audit_package_source_mounts(package_root, production_roots)?;
    let mut unconditional = BTreeSet::new();
    let mut production_impossible = BTreeSet::new();
    for (source, contexts) in &mounts {
        let production = contexts
            .iter()
            .any(|c| c.production_possible && c.cfg.is_empty());
        if production {
            unconditional.insert(source.clone());
        }
        if contexts.iter().all(|c| !c.production_possible) {
            production_impossible.insert(source.clone());
        }
    }
    Ok((
        mounts
            .into_iter()
            .map(|(source, contexts)| {
                (
                    source,
                    contexts
                        .into_iter()
                        .map(|context| context.logical_module_path)
                        .collect(),
                )
            })
            .collect(),
        explicit_paths,
        unconditional,
        production_impossible,
    ))
}

/// One physical source and all of its logical production/test mount contexts
/// in a Cargo workspace package.
#[derive(Clone)]
pub(crate) struct WorkspaceSourceMount {
    pub(crate) package: String,
    pub(crate) source_path: PathBuf,
    pub(crate) contexts: BTreeSet<SourceMountContext>,
    pub(crate) source: String,
}

/// Resolve every workspace production lib/bin module graph using the same
/// locked Cargo metadata and path rules as the handler ownership audit.
/// Every `#[path]` mount in the workspace, as repository-relative paths.
///
/// `parent` mounts `child`, and `test_only` says whether the declaration or the
/// child itself is `cfg(test)`. Emitted for the Python guard, which charges a
/// child's lines to its parent and has no business parsing Rust to find them.
///
/// Only `#[path]` declarations are reported. A plain `mod foo;` resolving to
/// `parent/foo.rs` by the ordinary rules is an extraction too, and its lines
/// currently leave the parent's charged total -- so a hotspot could be split
/// that way and the ratchet would accept the drop. Nothing in the tree does
/// this today; closing it means implementing Rust's default path resolution and
/// re-freezing every ratchet against the wider mount set, tracked as #220 and a
/// prerequisite for the `session.rs` split.
#[derive(Debug, serde::Serialize)]
pub(crate) struct PathModuleMount {
    parent: String,
    child: String,
    test_only: bool,
}

pub(crate) fn workspace_path_module_mounts(
    repository_root: &Path,
) -> Result<Vec<PathModuleMount>, String> {
    let metadata = workspace_metadata(repository_root)?;
    let workspace_members: BTreeSet<_> = required_array(&metadata, "workspace_members", "root")?
        .iter()
        .map(|member| {
            member
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| "cargo metadata workspace member is not a string".to_owned())
        })
        .collect::<Result<_, _>>()?;
    let scopes = package_audit_scopes(&metadata, &workspace_members)?;

    let per_package = crate::parallel::par_try_map(&scopes, |scope| {
        let details = audit_package_source_graph_details(&scope.root, &scope.production_roots)
            .map_err(|error| {
                format!(
                    "invalid production source graph for {}: {error}",
                    scope.name
                )
            })?;
        let mut pkg_mounts = Vec::with_capacity(details.explicit_path_mounts.len());
        for edge in &details.explicit_path_mounts {
            let inner_test_only = details
                .file_inner_cfg
                .get(&edge.child)
                .is_some_and(|cfgs| cfgs.iter().any(|cfg| cfg_is_test_only(cfg)));
            pkg_mounts.push(PathModuleMount {
                parent: crate::session_ownership::repository_relative_path(
                    repository_root,
                    &edge.parent,
                )?,
                child: crate::session_ownership::repository_relative_path(
                    repository_root,
                    &edge.child,
                )?,
                test_only: edge.declared_test_only || inner_test_only,
            });
        }
        Ok::<Vec<PathModuleMount>, String>(pkg_mounts)
    })?;

    let mut mounts: Vec<PathModuleMount> = per_package.into_iter().flatten().collect();
    mounts.sort_by(|left, right| (&left.parent, &left.child).cmp(&(&right.parent, &right.child)));
    // Conservative merge: a pair mounted both test-only and production-capable
    // is production-capable, because charging its lines as tests would take
    // them out of the production ceiling they belong to.
    mounts.dedup_by(|left, right| {
        if left.parent == right.parent && left.child == right.child {
            right.test_only = right.test_only && left.test_only;
            true
        } else {
            false
        }
    });
    Ok(mounts)
}

pub(crate) fn workspace_source_mounts(
    repository_root: &Path,
) -> Result<Vec<WorkspaceSourceMount>, String> {
    let metadata = workspace_metadata(repository_root)?;
    let workspace_members: BTreeSet<_> = required_array(&metadata, "workspace_members", "root")?
        .iter()
        .map(|member| {
            member
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| "cargo metadata workspace member is not a string".to_owned())
        })
        .collect::<Result<_, _>>()?;
    let scopes = package_audit_scopes(&metadata, &workspace_members)?;
    let per_package = crate::parallel::par_try_map(&scopes, |scope| {
        let mut details = audit_package_source_graph_details(&scope.root, &scope.production_roots)
            .map_err(|error| {
                format!(
                    "invalid production source graph for {}: {error}",
                    scope.name
                )
            })?;
        let spliced_contexts = spliced_child_contexts_from_graph(&details);
        let parents_with_path: BTreeSet<PathBuf> = details
            .explicit_path_mounts
            .iter()
            .map(|edge| edge.parent.clone())
            .collect();
        let mut pkg_mounts = Vec::new();
        for (source_path, contexts) in details.mounts {
            // Contexts reached through a `#[path]` arrive inside their parent's
            // spliced source, so analysing them here too would double-count
            // them. Any other context for the same file -- `mod foo;
            // #[path = "foo.rs"] mod alias;` is valid Rust and mounts one file
            // twice -- still needs analysing, so the contexts are filtered
            // rather than the file skipped.
            let remaining: BTreeSet<SourceMountContext> = contexts
                .into_iter()
                .filter(|context| {
                    !spliced_contexts.contains(&(
                        source_path.clone(),
                        context.logical_module_path.clone(),
                        context.cfg.clone(),
                    ))
                })
                .collect();
            if remaining.is_empty() {
                continue;
            }
            let source = if parents_with_path.contains(&source_path) {
                read_spliced_source(&source_path, &scope.root)?
            } else {
                details
                    .sources
                    .remove(&source_path)
                    .ok_or_else(|| format!("missing cached source for {}", source_path.display()))?
            };
            pkg_mounts.push(WorkspaceSourceMount {
                package: scope.name.clone(),
                source_path,
                contexts: remaining,
                source,
            });
        }
        Ok::<Vec<WorkspaceSourceMount>, String>(pkg_mounts)
    })?;
    let mut result: Vec<WorkspaceSourceMount> = per_package.into_iter().flatten().collect();
    result.sort_by(|left, right| {
        (&left.package, &left.source_path).cmp(&(&right.package, &right.source_path))
    });
    Ok(result)
}

fn is_owned_handler_mount(
    package_name: &str,
    logical_paths: &BTreeSet<String>,
    owners: &[CapabilityOwner],
) -> bool {
    owners.iter().any(|owner| package_name == owner.package)
        && logical_paths.len() == 1
        && logical_paths.iter().any(|path| {
            owners
                .iter()
                .any(|owner| owner.owns_module(package_name, path))
        })
}

#[cfg(test)]
pub(crate) fn audit_package_registration_sources(
    package_name: &str,
    sources: &BTreeMap<PathBuf, BTreeSet<String>>,
) -> Result<(), String> {
    let test_owner = CapabilityOwner {
        capability: "handler_registration".to_owned(),
        package: "wow-world".to_owned(),
        module: "crate::handlers".to_owned(),
        allow_descendants: true,
        tracking_issue: 153,
    };
    audit_package_registration_sources_with_owners(
        package_name,
        sources,
        &BTreeSet::new(),
        std::slice::from_ref(&test_owner),
        false,
    )
}

pub(crate) fn audit_package_registration_sources_with_owners(
    package_name: &str,
    sources: &BTreeMap<PathBuf, BTreeSet<String>>,
    production_impossible: &BTreeSet<PathBuf>,
    owners: &[CapabilityOwner],
    allow_local_data_module: bool,
) -> Result<(), String> {
    let mut errors = Vec::new();
    for (source_path, logical_paths) in sources {
        let owned = is_owned_handler_mount(package_name, logical_paths, owners);
        if owned || production_impossible.contains(source_path) {
            continue;
        }
        let source = fs::read_to_string(source_path)
            .map_err(|error| format!("cannot read {}: {error}", source_path.display()))?;
        if let Err(error) = analyze_registration_syntax_outside_handlers(
            source_path,
            &source,
            allow_local_data_module,
        ) {
            errors.push(format!("package {package_name}: {error}"));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

pub(crate) fn audit_registration_ownership(
    repository_root: &Path,
    owners: &[CapabilityOwner],
) -> Result<RegistrationOwnershipReport, String> {
    let metadata = workspace_metadata(repository_root)?;
    let registry_capable = registry_capable_package_ids(&metadata)?;
    let inventory_capable = inventory_dependency_packages(&metadata)?;
    let workspace_members: BTreeSet<_> = required_array(&metadata, "workspace_members", "root")?
        .iter()
        .map(|member| {
            member
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| "cargo metadata workspace member is not a string".to_owned())
        })
        .collect::<Result<_, _>>()?;
    let scopes = package_audit_scopes(&metadata, &workspace_members)?;

    let per_scope = crate::parallel::par_try_map(&scopes, |scope| {
        let (sources, explicit_paths, _, production_impossible) =
            audit_package_source_graph(&scope.root, &scope.production_roots).map_err(|error| {
                format!(
                    "invalid production source graph for {}: {error}",
                    scope.name
                )
            })?;
        let mut scope_scanned_files = Vec::new();
        let mut scope_macro_scan_files = Vec::new();
        let mut scope_errors = Vec::new();
        let mut scope_explicit_paths = 0usize;
        let mut scope_package_name = None;

        for source_path in sources.keys() {
            scope_macro_scan_files.push((scope.name.clone(), source_path.clone()));
            let source = fs::read_to_string(source_path)
                .map_err(|error| format!("cannot read {}: {error}", source_path.display()))?;
            let exported_macros = exported_macro_names(source_path, &source)?;
            if is_pinned_wow_logging_source(scope, source_path)? {
                let expected: Vec<_> = WOW_LOGGING_EXPORTED_MACROS
                    .iter()
                    .map(|name| (*name).to_owned())
                    .collect();
                if exported_macros != expected {
                    scope_errors.push(format!(
                        "package {} source {} changed the exact exported-macro surface: expected \
                         {expected:?}, found {exported_macros:?}",
                        scope.name,
                        source_path.display()
                    ));
                }
            } else if !exported_macros.is_empty() {
                scope_errors.push(format!(
                    "package {} source {} exports declarative macros outside the exact pinned \
                     wow-logging surface: {}",
                    scope.name,
                    source_path.display(),
                    exported_macros.join(", ")
                ));
            }
            let includes = include_macro_bodies(source_path, &source)?;
            if !includes.is_empty()
                && !is_pinned_wow_proto_include_surface(scope, source_path, &includes)?
            {
                scope_errors.push(format!(
                    "package {} source {} uses include! outside the exact pinned wow-proto \
                     generated-source surface; included source is outside the workspace handler \
                     ownership grammar",
                    scope.name,
                    source_path.display()
                ));
            }
            if registry_capable.contains(&scope.id) {
                continue;
            }
            let inventory_calls = inventory_registration_macro_fingerprints(source_path, &source)?;
            if is_pinned_wow_script_inventory_source(scope, source_path)? {
                let expected = pinned_wow_script_inventory_fingerprints()?;
                if inventory_calls != expected {
                    scope_errors.push(format!(
                        "package {} source {} changed the exact non-handler inventory macro \
                         surface: expected {expected:?}, found {inventory_calls:?}",
                        scope.name,
                        source_path.display()
                    ));
                }
            } else if !inventory_calls.is_empty() {
                scope_errors.push(format!(
                    "package {} source {} invokes inventory registration macros outside the \
                     exact pinned wow-script non-handler surface: {}",
                    scope.name,
                    source_path.display(),
                    inventory_calls.join(", ")
                ));
            }
            let alias_violations = if inventory_capable.contains(&scope.id) {
                registration_alias_violations(&source)?
            } else {
                data_module_alias_violations(&source)?
            };
            if !alias_violations.is_empty() {
                scope_errors.push(format!(
                    "package {} source {} exposes registration alias capability: {}",
                    scope.name,
                    source_path.display(),
                    alias_violations.join("; ")
                ));
            }
            let definitions = handler_capable_macro_definitions(source_path, &source)?;
            if !definitions.is_empty() {
                scope_errors.push(format!(
                    "package {} source {} defines handler-capable macro_rules! outside the \
                     declared handler-registration owner: {}",
                    scope.name,
                    source_path.display(),
                    definitions.join(", ")
                ));
            }
            let invocations = handler_capable_macro_invocations(source_path, &source)?;
            if !invocations.is_empty() {
                scope_errors.push(format!(
                    "package {} source {} invokes macros with handler-capable paths or source \
                     tokens outside the declared handler-registration owner: {}",
                    scope.name,
                    source_path.display(),
                    invocations.join(", ")
                ));
            }
        }
        if registry_capable.contains(&scope.id) {
            scope_package_name = Some(scope.name.clone());
            scope_explicit_paths = explicit_paths;
            for source_path in sources.keys() {
                scope_scanned_files.push((scope.name.clone(), source_path.clone()));
            }
            let allow_local_data_module = !inventory_capable.contains(&scope.id);
            if let Err(error) = audit_package_registration_sources_with_owners(
                &scope.name,
                &sources,
                &production_impossible,
                owners,
                allow_local_data_module,
            ) {
                scope_errors.push(error);
            }
        }
        Ok::<_, String>((
            scope_package_name,
            scope_explicit_paths,
            scope_scanned_files,
            scope_macro_scan_files,
            scope_errors,
        ))
    })?;

    let mut scanned_files = BTreeSet::new();
    let mut macro_scan_files = BTreeSet::new();
    let mut explicit_path_modules = 0usize;
    let mut errors = Vec::new();
    let mut package_names = Vec::new();
    for (pkg_name, pkg_explicit, pkg_scanned, pkg_macro_scan, pkg_errors) in per_scope {
        if let Some(name) = pkg_name {
            package_names.push(name);
        }
        explicit_path_modules += pkg_explicit;
        scanned_files.extend(pkg_scanned);
        macro_scan_files.extend(pkg_macro_scan);
        errors.extend(pkg_errors);
    }
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }

    Ok(RegistrationOwnershipReport {
        scanned_packages: registry_capable.len(),
        scanned_files: scanned_files.len(),
        macro_scan_packages: scopes.len(),
        macro_scan_files: macro_scan_files.len(),
        explicit_path_modules,
        package_names,
    })
}
