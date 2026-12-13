use super::*;

#[derive(Default)]
pub(super) struct RegistrarCallCount {
    pub(super) calls: usize,
    pub(super) references: usize,
    pub(super) wrong_path: bool,
}

pub(super) struct RegistrarCalls<'a> {
    pub(super) contracts: &'a [DirectRegistrarContract],
    pub(super) counts: std::collections::BTreeMap<&'static str, RegistrarCallCount>,
    pub(super) ambiguous_name: bool,
    pub(super) cfg: Vec<String>,
}

impl<'a> RegistrarCalls<'a> {
    pub(super) fn new(contracts: &'a [DirectRegistrarContract]) -> Self {
        Self {
            contracts,
            counts: std::collections::BTreeMap::new(),
            ambiguous_name: false,
            cfg: Vec::new(),
        }
    }

    fn contract_for_path(&mut self, path: &syn::Path) -> Option<DirectRegistrarContract> {
        let name = path.segments.last()?.ident.to_string();
        let mut matches = self
            .contracts
            .iter()
            .filter(|contract| contract.registrar == name.as_str());
        let contract = *matches.next()?;
        if matches.next().is_some() {
            self.ambiguous_name = true;
        }
        Some(contract)
    }

    pub(super) fn saw_call(&self) -> bool {
        self.counts
            .values()
            .any(|count| count.calls != 0 || count.references != 0)
    }
}

impl<'ast> Visit<'ast> for RegistrarCalls<'_> {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        // A `#[path]` test child arrives spliced inside its parent and calls
        // registrars for its own fixtures; those calls are not composition.
        if !crate::registrations::direct_builder::attributes_are_production(&item.attrs, &self.cfg)
        {
            return;
        }
        let previous = self.cfg.len();
        self.cfg = crate::ownership::extend_cfg_context(&self.cfg, &item.attrs);
        syn::visit::visit_item_mod(self, item);
        self.cfg.truncate(previous);
    }

    fn visit_expr_path(&mut self, path: &'ast syn::ExprPath) {
        if let Some(contract) = self.contract_for_path(&path.path) {
            let count = self.counts.entry(contract.registrar).or_default();
            count.references += 1;
            let crate_name = crate_ident(contract.package);
            if !path_is(&path.path, &[crate_name.as_str(), contract.registrar]) {
                count.wrong_path = true;
            }
        }
        syn::visit::visit_expr_path(self, path);
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let Expr::Path(path) = &*call.func {
            if let Some(contract) = self.contract_for_path(&path.path) {
                self.counts.entry(contract.registrar).or_default().calls += 1;
            }
        }
        syn::visit::visit_expr_call(self, call);
    }
}

pub(super) fn tree_mentions(tree: &UseTree, expected: &str) -> bool {
    match tree {
        UseTree::Path(path) => path.ident == expected || tree_mentions(&path.tree, expected),
        UseTree::Name(name) => name.ident == expected,
        UseTree::Rename(rename) => rename.ident == expected || rename.rename == expected,
        UseTree::Group(group) => group.items.iter().any(|item| tree_mentions(item, expected)),
        UseTree::Glob(_) => false,
    }
}

fn exact_facade_tree(tree: &UseTree, child: &str, expected_exports: &[&str]) -> bool {
    let UseTree::Path(path) = tree else {
        return false;
    };
    if path.ident != child {
        return false;
    }
    let actual_names: Vec<String> = match &*path.tree {
        UseTree::Name(name) if expected_exports.len() == 1 => vec![name.ident.to_string()],
        UseTree::Group(group) => {
            let Some(names): Option<Vec<_>> = group
                .items
                .iter()
                .map(|item| match item {
                    UseTree::Name(name) => Some(name.ident.to_string()),
                    _ => None,
                })
                .collect()
            else {
                return false;
            };
            names
        }
        _ => return false,
    };
    if actual_names.len() != expected_exports.len() {
        return false;
    }
    let actual: std::collections::BTreeSet<_> = actual_names.iter().cloned().collect();
    actual_names.len() == expected_exports.len()
        && actual.len() == expected_exports.len()
        && expected_exports
            .iter()
            .all(|expected| actual.contains(*expected))
}

pub(super) fn exact_facade(
    item: &ItemUse,
    mount: &WorkspaceSourceMount,
    contract: DirectRegistrarContract,
) -> Option<&'static str> {
    if !item.attrs.is_empty()
        || item.leading_colon.is_some()
        || !matches!(&item.vis, Visibility::Public(_))
    {
        return None;
    }
    let context = (mount.contexts.len() == 1)
        .then(|| mount.contexts.iter().next())
        .flatten()?;
    if mount.package != contract.package
        || !context.production_possible
        || !context.cfg.is_empty()
        || !context.test_possible
    {
        return None;
    }
    let facade = contract
        .facades
        .iter()
        .find(|facade| facade.module == context.logical_module_path)?;
    if !exact_facade_tree(&item.tree, facade.child, facade.exports) {
        return None;
    }
    Some(facade.module)
}

pub(super) fn context_is(context: &SourceMountContext, module: &str, fixture: bool) -> bool {
    context.logical_module_path == module
        && context.production_possible
        && context.cfg.is_empty()
        && (!fixture || context.test_possible)
}

pub(super) fn analyzed_direct_registrars(
    mounts: &[WorkspaceSourceMount],
    configured: &[DirectRegistrarContract],
) -> Result<Vec<DirectRegistrarContract>, String> {
    let mut result = Vec::new();
    let mut names = std::collections::BTreeSet::new();
    for contract in configured {
        if !names.insert(contract.registrar) {
            return Err(format!(
                "direct registrar function name {} is ambiguous across owner contracts",
                contract.registrar
            ));
        }
        if contract.facades.is_empty() {
            return Err(format!(
                "direct registrar {} must declare its exact public facade mounts",
                contract.registrar
            ));
        }
        let mut facade_modules = std::collections::BTreeSet::new();
        if contract
            .facades
            .iter()
            .any(|facade| !facade_modules.insert(facade.module))
        {
            return Err(format!(
                "direct registrar {} repeats a public facade module",
                contract.registrar
            ));
        }
        let mut declarations = 0usize;
        for mount in mounts
            .iter()
            .filter(|mount| mount.package == contract.package)
        {
            let syntax = syn::parse_file(&mount.source).map_err(|error| {
                format!("cannot parse {}: {error}", mount.source_path.display())
            })?;
            let count = syntax
                .items
                .iter()
                .filter(|item| declared_registrar(item, *contract))
                .count();
            if count == 0 {
                continue;
            }
            if mount.contexts.len() != 1 {
                return Err(format!(
                    "direct registrar {} has an ambiguous source mount at {}",
                    contract.registrar,
                    mount.source_path.display()
                ));
            }
            let context = mount.contexts.iter().next().expect("one source context");
            if !context.production_possible || !context.test_possible || !context.cfg.is_empty() {
                return Err(format!(
                    "direct registrar {} must be mounted unconditionally for production and tests at {}",
                    contract.registrar,
                    mount.source_path.display()
                ));
            }
            let report = analyze_contract_source(
                *contract,
                &mount.package,
                &context.logical_module_path,
                &mount.source_path,
                &mount.source,
            )?;
            declarations += report.registrar_count;
            if report.registrar_count == 1 {
                result.push(
                    report
                        .contract
                        .expect("analyzed registrar carries its contract"),
                );
            }
        }
        if declarations != 1 {
            return Err(format!(
                "expected exactly one analyzed {} registrar, found {declarations}",
                contract.owner
            ));
        }
    }
    if result.is_empty() {
        return Err("no finite direct registrar contracts were analyzed".to_owned());
    }
    Ok(result)
}

pub(super) fn declared_registrar(item: &Item, contract: DirectRegistrarContract) -> bool {
    matches!(item, Item::Fn(function) if function.sig.ident == contract.registrar)
}

#[derive(Default)]
pub(super) struct OwnerModuleShadows {
    pub(super) package_names: std::collections::BTreeSet<String>,
    pub(super) shadowed: std::collections::BTreeSet<String>,
}

impl<'ast> Visit<'ast> for OwnerModuleShadows {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        let name = item.ident.to_string();
        if self.package_names.contains(&name) {
            self.shadowed.insert(name);
        }
        syn::visit::visit_item_mod(self, item);
    }
}
