use super::*;

pub(in crate::persistence_access) fn collect_free_functions(
    items: &[Item],
    module_path: &[String],
    cfg: &[String],
    source_class: PersistenceSourceClass,
    errors: &mut Vec<String>,
    output: &mut BTreeSet<String>,
) {
    for item in items {
        match item {
            Item::Fn(function)
                if source_class_allows(
                    source_class,
                    cfg,
                    &function.attrs,
                    errors,
                    "free function",
                ) =>
            {
                let mut path = module_path.to_vec();
                path.push(normalized_ident(&function.sig.ident));
                output.insert(path.join("::"));
            }
            Item::Mod(item_mod)
                if source_class_allows(
                    source_class,
                    cfg,
                    &item_mod.attrs,
                    errors,
                    "inline module",
                ) =>
            {
                if let Some((_, nested)) = &item_mod.content {
                    let mut child_path = module_path.to_vec();
                    child_path.push(normalized_ident(&item_mod.ident));
                    let child_cfg = item_cfg(cfg, &item_mod.attrs);
                    collect_free_functions(
                        nested,
                        &child_path,
                        &child_cfg,
                        source_class,
                        errors,
                        output,
                    );
                }
            }
            _ => {}
        }
    }
}

pub(in crate::persistence_access) fn resolve_public_free_function_reexports(
    reexports: &BTreeMap<(String, PersistenceSourceClass), Vec<(String, String)>>,
    dependencies: &WorkspaceDependencyAliases,
    registries: &mut BTreeMap<(String, PersistenceSourceClass), BTreeSet<String>>,
) {
    let pass_limit = reexports.values().map(Vec::len).sum::<usize>() + 1;
    for _ in 0..pass_limit {
        let snapshot = registries.clone();
        for (consumer_key, aliases) in reexports {
            let (consumer, source_class) = (&consumer_key.0, consumer_key.1);
            let dependency_roots = match source_class {
                PersistenceSourceClass::Production => dependencies.production.get(consumer),
                PersistenceSourceClass::TestFixture => dependencies.test.get(consumer),
            };
            for (export, source) in aliases {
                let glob = (source == "*" || source.ends_with("::*"))
                    && (export == "*" || export.ends_with("::*"));
                let source = if source == "*" {
                    ""
                } else {
                    source.strip_suffix("::*").unwrap_or(source)
                };
                let export = if export == "*" {
                    ""
                } else {
                    export.strip_suffix("::*").unwrap_or(export)
                };
                let mut source_parts = source.split("::");
                let source_root = source_parts.next().unwrap_or_default();
                let dependency_root = dependency_roots
                    .into_iter()
                    .flat_map(|aliases| aliases.values())
                    .find(|root| root.as_str() == source_root);
                let (provider_key, source_fn) = if let Some(provider_root) = dependency_root {
                    let provider = snapshot.keys().find_map(|(candidate, candidate_class)| {
                        (*candidate_class == source_class
                            && candidate.replace('-', "_") == provider_root.as_str())
                        .then_some(candidate.clone())
                    });
                    let Some(provider) = provider else {
                        continue;
                    };
                    (
                        (provider, source_class),
                        source_parts.collect::<Vec<_>>().join("::"),
                    )
                } else {
                    (consumer_key.clone(), source.to_owned())
                };
                let Some(provider_fns) = snapshot.get(&provider_key) else {
                    continue;
                };
                let source_prefix = (!source_fn.is_empty())
                    .then(|| format!("{source_fn}::"))
                    .unwrap_or_default();
                let target = registries.entry(consumer_key.clone()).or_default();
                for fn_path in provider_fns {
                    if glob {
                        let Some(suffix) = fn_path.strip_prefix(&source_prefix) else {
                            continue;
                        };
                        if !suffix.contains("::") {
                            let exported = if export.is_empty() {
                                suffix.to_owned()
                            } else {
                                format!("{export}::{suffix}")
                            };
                            target.insert(exported);
                        }
                    } else if fn_path == &source_fn {
                        target.insert(export.to_owned());
                    }
                }
            }
        }
        if registries == &snapshot {
            break;
        }
    }
}

pub(in crate::persistence_access) fn dependency_scoped_free_function_cache(
    registries: &BTreeMap<(String, PersistenceSourceClass), BTreeSet<String>>,
    dependencies: &WorkspaceDependencyAliases,
) -> BTreeMap<(String, PersistenceSourceClass), std::sync::Arc<BTreeSet<String>>> {
    let mut consumers = registries.keys().cloned().collect::<BTreeSet<_>>();
    consumers.extend(
        dependencies
            .production
            .keys()
            .cloned()
            .map(|package| (package, PersistenceSourceClass::Production)),
    );
    consumers.extend(
        dependencies
            .test
            .keys()
            .cloned()
            .map(|package| (package, PersistenceSourceClass::TestFixture)),
    );
    consumers
        .into_iter()
        .map(|key| {
            let (package, source_class) = (&key.0, key.1);
            let mut scoped = registries.get(&key).cloned().unwrap_or_default();
            let aliases = match source_class {
                PersistenceSourceClass::Production => dependencies.production.get(package),
                PersistenceSourceClass::TestFixture => dependencies.test.get(package),
            };
            for provider_root in aliases
                .into_iter()
                .flat_map(|aliases| aliases.values())
                .collect::<BTreeSet<_>>()
            {
                if provider_root == "sqlx" {
                    continue;
                }
                let provider = registries.keys().find_map(|(candidate, candidate_class)| {
                    (*candidate_class == source_class
                        && candidate.replace('-', "_") == provider_root.as_str())
                    .then_some(candidate)
                });
                let Some(provider) = provider else {
                    continue;
                };
                if let Some(entries) = registries.get(&(provider.clone(), source_class)) {
                    for fn_path in entries {
                        scoped.insert(format!("{provider_root}::{fn_path}"));
                    }
                }
            }
            (key, std::sync::Arc::new(scoped))
        })
        .collect()
}

/// Propagate crate-private/local `use` re-exports (`pub(crate) use`,
/// `pub(super) use`, module imports) of free functions within each package
/// after dependency scoping (#1453).
pub(in crate::persistence_access) fn resolve_local_free_function_imports(
    imports: &BTreeMap<(String, PersistenceSourceClass), Vec<(String, String)>>,
    caches: &mut BTreeMap<(String, PersistenceSourceClass), std::sync::Arc<BTreeSet<String>>>,
) {
    for (key, aliases) in imports {
        let Some(cache) = caches.get_mut(key) else {
            continue;
        };
        let registry = std::sync::Arc::make_mut(cache);
        let mut glob_aliases = Vec::new();
        let mut exact_aliases = Vec::new();
        for (export, source) in aliases {
            if let (Some(export), Some(source)) =
                (export.strip_suffix('*'), source.strip_suffix('*'))
            {
                glob_aliases.push((export, source));
            } else {
                exact_aliases.push((export.as_str(), source.as_str()));
            }
        }
        glob_aliases.sort_unstable();
        glob_aliases.dedup();
        exact_aliases.sort_unstable();
        exact_aliases.dedup();

        // Pass 0 queries prefix ranges on `registry`; subsequent passes query
        // only the newly inserted frontier from the previous pass so the fixed
        // point is identical without cloning the whole set on every pass.
        let mut frontier: Option<BTreeSet<String>> = None;
        for _ in 0..=aliases.len() {
            let mut additions = Vec::new();
            let source_set: &BTreeSet<String> = frontier.as_ref().unwrap_or(registry);
            for &(export, source) in &glob_aliases {
                for name in source_set.range::<str, _>((
                    std::ops::Bound::Included(source),
                    std::ops::Bound::Unbounded,
                )) {
                    let Some(suffix) = name.strip_prefix(source) else {
                        break;
                    };
                    if !suffix.contains("::") {
                        let imported = format!("{export}{suffix}");
                        if !registry.contains(&imported) {
                            additions.push(imported);
                        }
                    }
                }
            }
            for &(export, source) in &exact_aliases {
                if source_set.contains(source) && !registry.contains(export) {
                    additions.push(export.to_owned());
                }
            }
            if additions.is_empty() {
                break;
            }
            let mut next_frontier = BTreeSet::new();
            for item in additions {
                if registry.insert(item.clone()) {
                    next_frontier.insert(item);
                }
            }
            if next_frontier.is_empty() {
                break;
            }
            frontier = Some(next_frontier);
        }
    }
}

pub(in crate::persistence_access) fn dependency_scoped_trait_supertrait_cache(
    registries: &BTreeMap<(String, PersistenceSourceClass), BTreeMap<String, BTreeSet<String>>>,
    trait_names: &BTreeMap<(String, PersistenceSourceClass), BTreeSet<String>>,
    dependencies: &WorkspaceDependencyAliases,
) -> BTreeMap<(String, PersistenceSourceClass), std::sync::Arc<BTreeMap<String, BTreeSet<String>>>>
{
    let mut consumers = registries.keys().cloned().collect::<BTreeSet<_>>();
    consumers.extend(
        dependencies
            .production
            .keys()
            .cloned()
            .map(|package| (package, PersistenceSourceClass::Production)),
    );
    consumers.extend(
        dependencies
            .test
            .keys()
            .cloned()
            .map(|package| (package, PersistenceSourceClass::TestFixture)),
    );
    consumers
        .into_iter()
        .map(|key| {
            let (package, source_class) = (&key.0, key.1);
            let mut scoped = registries.get(&key).cloned().unwrap_or_default();
            let aliases = match source_class {
                PersistenceSourceClass::Production => dependencies.production.get(package),
                PersistenceSourceClass::TestFixture => dependencies.test.get(package),
            };
            for provider_root in aliases
                .into_iter()
                .flat_map(|aliases| aliases.values())
                .collect::<BTreeSet<_>>()
            {
                let provider = registries.keys().find_map(|(candidate, candidate_class)| {
                    (*candidate_class == source_class
                        && candidate.replace('-', "_") == provider_root.as_str())
                    .then_some(candidate)
                });
                let Some(provider) = provider else {
                    continue;
                };
                let provider_key = (provider.clone(), source_class);
                let provider_names = trait_names.get(&provider_key);
                if let Some(entries) = registries.get(&provider_key) {
                    for (trait_path, supertraits) in entries {
                        scoped.insert(
                            format!("{provider_root}::{trait_path}"),
                            supertraits
                                .iter()
                                .map(|supertrait| {
                                    if provider_names
                                        .is_some_and(|names| names.contains(supertrait))
                                    {
                                        format!("{provider_root}::{supertrait}")
                                    } else {
                                        supertrait.clone()
                                    }
                                })
                                .collect(),
                        );
                    }
                }
            }
            (key, std::sync::Arc::new(scoped))
        })
        .collect()
}

pub(in crate::persistence_access) fn dependency_scoped_registry_cache<
    K,
    V,
    QualifyKey,
    QualifyValue,
>(
    registries: &BTreeMap<(String, PersistenceSourceClass), BTreeMap<K, V>>,
    named_type_registries: &BTreeMap<
        (String, PersistenceSourceClass),
        BTreeMap<String, VariableInfo>,
    >,
    dependencies: &WorkspaceDependencyAliases,
    qualify_key: QualifyKey,
    qualify_value: QualifyValue,
) -> BTreeMap<(String, PersistenceSourceClass), std::sync::Arc<BTreeMap<K, V>>>
where
    K: Clone + Ord,
    V: Clone,
    QualifyKey: Fn(&str, &K) -> K,
    QualifyValue: Fn(&str, &BTreeMap<String, VariableInfo>, &V) -> V,
{
    let empty_named_types = BTreeMap::new();
    let mut consumers = registries.keys().cloned().collect::<BTreeSet<_>>();
    consumers.extend(
        dependencies
            .production
            .keys()
            .cloned()
            .map(|package| (package, PersistenceSourceClass::Production)),
    );
    consumers.extend(
        dependencies
            .test
            .keys()
            .cloned()
            .map(|package| (package, PersistenceSourceClass::TestFixture)),
    );
    consumers
        .into_iter()
        .map(|key| {
            let (package, source_class) = (&key.0, key.1);
            let mut scoped = registries.get(&key).cloned().unwrap_or_default();
            let aliases = match source_class {
                PersistenceSourceClass::Production => dependencies.production.get(package),
                PersistenceSourceClass::TestFixture => dependencies.test.get(package),
            };
            for provider_root in aliases
                .into_iter()
                .flat_map(|aliases| aliases.values())
                .collect::<BTreeSet<_>>()
            {
                let provider = registries.keys().find_map(|(candidate, candidate_class)| {
                    (*candidate_class == source_class
                        && candidate.replace('-', "_") == provider_root.as_str())
                    .then_some(candidate)
                });
                let Some(provider) = provider else {
                    continue;
                };
                let provider_key = (provider.clone(), source_class);
                let provider_named_types = named_type_registries
                    .get(&provider_key)
                    .unwrap_or(&empty_named_types);
                if let Some(entries) = registries.get(&provider_key) {
                    for (entry_key, value) in entries {
                        scoped.insert(
                            qualify_key(provider_root, entry_key),
                            qualify_value(provider_root, provider_named_types, value),
                        );
                    }
                }
            }
            (key, std::sync::Arc::new(scoped))
        })
        .collect()
}
