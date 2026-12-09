//! Per-item persistence-operation and parameter-use scans.
//!
//! Separated from the persistence-access root under #634. Behaviour is
//! preserved; this module owns no new state.

use super::*;

#[derive(Default)]
pub(super) struct PersistenceOperationSyntax<'a> {
    pub(super) symbols: BTreeSet<String>,
    pub(super) generic_types: BTreeSet<String>,
    /// Each counted site by syntax-node address, so the generic-function
    /// check can drop exactly the sites the body analyzer resolved (#1437, #1453).
    pub(super) sites: BTreeMap<usize, String>,
    /// Module symbols of the body being scanned, used to verify whether a
    /// qualified call resolves to an inventoried workspace free function (#1453).
    pub(super) module_symbols: Option<&'a ModuleSymbols>,
    /// Functions of the inherent impl whose method body this is. `Self::name`
    /// for one of them calls a body inventoried, and guarded, at its own
    /// definition, like a workspace free function (#1437). Cleared inside
    /// nested `impl`/`trait`/`fn` items where `Self` is not the outer impl (#1453).
    pub(super) same_impl_functions: Option<&'a BTreeSet<String>>,
}

impl<'ast> Visit<'ast> for PersistenceOperationSyntax<'_> {
    fn visit_item_impl(&mut self, item_impl: &'ast ItemImpl) {
        let saved = self.same_impl_functions.take();
        syn::visit::visit_item_impl(self, item_impl);
        self.same_impl_functions = saved;
    }

    fn visit_item_trait(&mut self, item_trait: &'ast ItemTrait) {
        let saved = self.same_impl_functions.take();
        syn::visit::visit_item_trait(self, item_trait);
        self.same_impl_functions = saved;
    }

    fn visit_item_fn(&mut self, item_fn: &'ast ItemFn) {
        let saved = self.same_impl_functions.take();
        syn::visit::visit_item_fn(self, item_fn);
        self.same_impl_functions = saved;
    }

    fn visit_expr_method_call(&mut self, method: &'ast ExprMethodCall) {
        let name = normalized_ident(&method.method);
        let calls_same_impl_on_self = is_bare_self_expr(&method.receiver)
            && self
                .same_impl_functions
                .is_some_and(|functions| functions.contains(&name));
        if !matches!(name.as_str(), "new" | "open")
            && !calls_same_impl_on_self
            && PersistenceOperation::from_executor_method(&name).is_some()
        {
            self.sites
                .insert(std::ptr::from_ref(method) as usize, name.clone());
            self.symbols.insert(name);
        }
        syn::visit::visit_expr_method_call(self, method);
    }

    fn visit_expr_call(&mut self, call: &'ast ExprCall) {
        if let Expr::Path(path) = call.func.as_ref()
            && path.path.segments.len() >= 2
            && let Some(name) = last_path_name(&path.path)
            && name != "new"
            && PersistenceOperation::from_executor_method(&name).is_some()
            && !self.module_symbols.is_some_and(|symbols| {
                names_inventoried_free_function(path, symbols, &self.generic_types)
            })
            && !self
                .same_impl_functions
                .is_some_and(|functions| names_same_impl_function(path, functions))
        {
            let owner = path
                .path
                .segments
                .iter()
                .nth_back(1)
                .map(|segment| normalized_ident(&segment.ident));
            if name != "open" || owner.is_some_and(|owner| self.generic_types.contains(&owner)) {
                self.sites
                    .insert(std::ptr::from_ref(call) as usize, name.clone());
                self.symbols.insert(name);
            }
        }
        syn::visit::visit_expr_call(self, call);
    }
}

/// Whether `path` resolves to an inventoried module-level free function
/// (`Item::Fn` or its public re-export) in this package or a direct workspace
/// dependency (#1437, #1453).
///
/// Uses the exact `workspace_free_functions` registry instead of naming
/// heuristics: a lowercase struct/trait associated function, an uninventoried
/// external crate, or `sqlx` (which is excluded from `workspace_free_functions`)
/// will never match.
pub(super) fn names_inventoried_free_function(
    path: &syn::ExprPath,
    symbols: &ModuleSymbols,
    generic_types: &BTreeSet<String>,
) -> bool {
    let segments = &path.path.segments;
    if path.qself.is_some() || path.path.leading_colon.is_some() || segments.len() < 2 {
        return false;
    }
    if !segments.iter().take(segments.len() - 1).all(|segment| {
        let name = normalized_ident(&segment.ident);
        matches!(segment.arguments, syn::PathArguments::None) && !generic_types.contains(&name)
    }) {
        return false;
    }
    let root = normalized_ident(&segments[0].ident);
    let root_is_sqlx = symbols
        .dependency_crate_aliases
        .get(&root)
        .is_some_and(|provider| provider == "sqlx");
    if root_is_sqlx {
        return false;
    }
    let canonical = canonical_path_names(path_names(&path.path), symbols).join("::");
    symbols.workspace_free_functions.contains(&canonical)
}

pub(super) fn persistence_operations_in_syntax(item: &Item) -> BTreeSet<String> {
    let mut visitor = PersistenceOperationSyntax::default();
    visitor.visit_item(item);
    visitor.symbols
}

fn is_bare_self_expr(expr: &Expr) -> bool {
    match expr {
        Expr::Path(path) => {
            path.qself.is_none()
                && path.path.leading_colon.is_none()
                && path.path.segments.len() == 1
                && path.path.segments[0].ident == "self"
        }
        Expr::Paren(paren) => is_bare_self_expr(&paren.expr),
        Expr::Group(group) => is_bare_self_expr(&group.expr),
        _ => false,
    }
}

/// Whether `path` is exactly `Self::name` for a function of the same
/// inherent impl (#1437).
pub(super) fn names_same_impl_function(
    path: &syn::ExprPath,
    same_impl_functions: &BTreeSet<String>,
) -> bool {
    let segments = &path.path.segments;
    path.qself.is_none()
        && path.path.leading_colon.is_none()
        && segments.len() == 2
        && segments[0].ident == "Self"
        && segments
            .iter()
            .all(|segment| matches!(segment.arguments, syn::PathArguments::None))
        && same_impl_functions.contains(&normalized_ident(&segments[1].ident))
}

/// Persistence-shaped sites in a generic function body, by syntax-node
/// address. Free-function calls resolving into `symbols.workspace_free_functions`
/// are not sites.
pub(super) fn generic_persistence_operation_sites(
    block: &syn::Block,
    generic_types: BTreeSet<String>,
    symbols: &ModuleSymbols,
    same_impl_functions: Option<&BTreeSet<String>>,
) -> BTreeMap<usize, String> {
    let mut visitor = PersistenceOperationSyntax {
        generic_types,
        module_symbols: Some(symbols),
        same_impl_functions,
        ..PersistenceOperationSyntax::default()
    };
    visitor.visit_block(block);
    visitor.sites
}

#[derive(Default)]
pub(super) struct CalledParameterInputs {
    pub(super) parameters: BTreeMap<String, usize>,
    pub(super) called: BTreeSet<usize>,
}

impl<'ast> Visit<'ast> for CalledParameterInputs {
    fn visit_expr_call(&mut self, call: &'ast ExprCall) {
        if let Expr::Path(path) = call.func.as_ref()
            && path.qself.is_none()
            && path.path.segments.len() == 1
            && let Some(name) = last_path_name(&path.path)
            && let Some(index) = self.parameters.get(&name)
        {
            self.called.insert(*index);
        }
        syn::visit::visit_expr_call(self, call);
    }
}

pub(super) fn called_parameter_inputs(function: &ItemFn) -> BTreeSet<usize> {
    let parameters = function
        .sig
        .inputs
        .iter()
        .enumerate()
        .filter_map(|(index, input)| {
            let FnArg::Typed(typed) = input else {
                return None;
            };
            let Pat::Ident(ident) = typed.pat.as_ref() else {
                return None;
            };
            Some((normalized_ident(&ident.ident), index))
        })
        .collect();
    let mut visitor = CalledParameterInputs {
        parameters,
        ..CalledParameterInputs::default()
    };
    visitor.visit_block(&function.block);
    visitor.called
}

#[derive(Default)]
pub(super) struct MutableParameterWrites {
    pub(super) parameters: BTreeMap<String, usize>,
    pub(super) written: BTreeSet<usize>,
    pub(super) receiver_fields: BTreeSet<String>,
}

impl<'ast> Visit<'ast> for MutableParameterWrites {
    fn visit_expr_assign(&mut self, assignment: &'ast syn::ExprAssign) {
        if let Some((root, projections)) = assignment_place(&assignment.left)
            && root == "self"
            && let Some(PlaceProjection::Field(field)) = projections.first()
        {
            self.receiver_fields.insert(field.clone());
        }
        if let Some((root, _)) = assignment_place(&assignment.left)
            && let Some(index) = self.parameters.get(&root)
        {
            self.written.insert(*index);
        }
        if let Expr::Unary(unary) = assignment.left.as_ref()
            && matches!(unary.op, syn::UnOp::Deref(_))
            && let Some(name) = simple_assignment_name(&unary.expr)
            && let Some(index) = self.parameters.get(&name)
        {
            self.written.insert(*index);
        }
        syn::visit::visit_expr_assign(self, assignment);
    }
}

pub(super) fn mutable_method_writes(
    method: &syn::ImplItemFn,
) -> (BTreeSet<String>, BTreeSet<usize>) {
    let receiver_is_mutable = method.sig.inputs.first().is_some_and(
        |input| matches!(input, FnArg::Receiver(receiver) if receiver.mutability.is_some()),
    );
    let parameters = method
        .sig
        .inputs
        .iter()
        .enumerate()
        .filter_map(|(index, input)| {
            let FnArg::Typed(typed) = input else {
                return None;
            };
            let Type::Reference(reference) = typed.ty.as_ref() else {
                return None;
            };
            if reference.mutability.is_none() {
                return None;
            }
            let Pat::Ident(ident) = typed.pat.as_ref() else {
                return None;
            };
            Some((normalized_ident(&ident.ident), index.saturating_sub(1)))
        })
        .collect();
    let mut visitor = MutableParameterWrites {
        parameters,
        ..MutableParameterWrites::default()
    };
    visitor.visit_block(&method.block);
    let receiver_fields = receiver_is_mutable
        .then_some(visitor.receiver_fields)
        .unwrap_or_default();
    (receiver_fields, visitor.written)
}

pub(super) fn mutable_parameter_writes(function: &ItemFn) -> BTreeSet<usize> {
    let parameters = function
        .sig
        .inputs
        .iter()
        .enumerate()
        .filter_map(|(index, input)| {
            let FnArg::Typed(typed) = input else {
                return None;
            };
            let Type::Reference(reference) = typed.ty.as_ref() else {
                return None;
            };
            if reference.mutability.is_none() {
                return None;
            }
            let Pat::Ident(ident) = typed.pat.as_ref() else {
                return None;
            };
            Some((normalized_ident(&ident.ident), index))
        })
        .collect();
    let mut visitor = MutableParameterWrites {
        parameters,
        ..MutableParameterWrites::default()
    };
    visitor.visit_block(&function.block);
    visitor.written
}

pub(super) fn item_cfg(parent: &[String], attributes: &[Attribute]) -> Vec<String> {
    extend_cfg_context(parent, attributes)
}

pub(super) fn source_class_allows(
    source_class: PersistenceSourceClass,
    parent: &[String],
    attributes: &[Attribute],
    errors: &mut Vec<String>,
    owner: &str,
) -> bool {
    let production = cfg_context_allows_production(parent, attributes);
    let test = cfg_context_allows_test(parent, attributes);
    match (production, test) {
        (Ok(production), Ok(test)) => match source_class {
            PersistenceSourceClass::Production => production,
            PersistenceSourceClass::TestFixture => test,
        },
        (production, test) => {
            if let Err(error) = production {
                errors.push(format!("invalid cfg (production) on {owner}: {error}"));
            }
            if let Err(error) = test {
                errors.push(format!("invalid cfg (test) on {owner}: {error}"));
            }
            false
        }
    }
}
