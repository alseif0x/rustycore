use super::*;

/// The exact expansion `$builder.register(PacketHandlerEntry { .. })?`.
fn builder_registration_macro_expansion(
    expansion: &TokenStream,
    builder_metavariable: &str,
    opcode_metavariable: &str,
) -> Result<(), String> {
    let mut trees: Vec<TokenTree> = expansion.clone().into_iter().collect();
    if token_is_punct(trees.last(), ';') {
        trees.pop();
    }
    let expected = "the expansion must be exactly one `$builder.register(PacketHandlerEntry { .. })?` statement";
    let [dollar, builder, dot, register, arguments, question] = trees.as_slice() else {
        return Err(expected.to_owned());
    };
    let (TokenTree::Punct(dollar), TokenTree::Ident(builder), TokenTree::Punct(dot)) =
        (dollar, builder, dot)
    else {
        return Err(expected.to_owned());
    };
    let (TokenTree::Ident(register), TokenTree::Group(arguments), TokenTree::Punct(question)) =
        (register, arguments, question)
    else {
        return Err(expected.to_owned());
    };
    if dollar.as_char() != '$'
        || dot.as_char() != '.'
        || question.as_char() != '?'
        || !ident_is(builder, builder_metavariable)
        || !ident_is(register, "register")
    {
        return Err(expected.to_owned());
    }
    if count_macro_metavariable(expansion, builder_metavariable) != 1 {
        return Err(format!(
            "the expansion must use ${builder_metavariable} exactly once, as the register receiver"
        ));
    }
    let mut expected_metavariables = BTreeSet::new();
    expected_metavariables.insert(builder_metavariable.to_owned());
    expected_metavariables.insert(opcode_metavariable.to_owned());
    let metavariables = macro_metavariables(expansion);
    if metavariables != expected_metavariables {
        return Err(format!(
            "the expansion may reference only ${builder_metavariable} and ${opcode_metavariable}; \
             found {metavariables:?}"
        ));
    }
    let substituted =
        substitute_macro_metavariable(&arguments.stream(), opcode_metavariable, OPCODE_PLACEHOLDER);
    let expression: Expr = syn::parse2(substituted).map_err(|error| {
        format!("the register argument must be one PacketHandlerEntry literal: {error}")
    })?;
    let Expr::Struct(entry) = expression else {
        return Err("the register argument must be a PacketHandlerEntry struct literal".to_owned());
    };
    if entry.qself.is_some()
        || entry.path.leading_colon.is_some()
        || entry.path.segments.len() != 1
        || !entry
            .path
            .segments
            .first()
            .is_some_and(|segment| ident_is(&segment.ident, "PacketHandlerEntry"))
        || entry.rest.is_some()
    {
        return Err(
            "the register argument must be a plain PacketHandlerEntry struct literal".to_owned(),
        );
    }
    let fields = ["opcode", "status", "processing", "handler_name", "handler"];
    if entry.fields.len() != fields.len()
        || !entry.fields.iter().zip(fields).all(|(field, expected)| {
            matches!(&field.member, syn::Member::Named(name) if ident_is(name, expected))
        })
    {
        return Err(format!(
            "the PacketHandlerEntry literal must declare exactly {fields:?} in order"
        ));
    }
    let opcode_field = entry.fields.iter().find(
        |field| matches!(&field.member, syn::Member::Named(name) if ident_is(name, "opcode")),
    );
    let Some(Expr::Path(opcode_path)) = opcode_field.map(|field| &field.expr) else {
        return Err("the entry opcode must be a ClientOpcodes path".to_owned());
    };
    if opcode_path.qself.is_some()
        || opcode_path.path.leading_colon.is_some()
        || opcode_path.path.segments.len() != 2
        || !ident_is(&opcode_path.path.segments[0].ident, "ClientOpcodes")
        || !ident_is(&opcode_path.path.segments[1].ident, OPCODE_PLACEHOLDER)
    {
        return Err(format!(
            "the entry opcode must be exactly `ClientOpcodes::${opcode_metavariable}`"
        ));
    }
    Ok(())
}

/// A structurally valid statement macro that expands to exactly one
/// `$builder.register(PacketHandlerEntry { .. })?`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct BuilderRegistrationMacro {
    /// Declared macro name.
    pub(crate) name: String,
    /// The matcher's builder metavariable.
    pub(crate) builder_metavariable: String,
    /// The matcher's opcode metavariable.
    pub(crate) opcode_metavariable: String,
}

/// Validate one `macro_rules!` definition against the closed builder registration
/// macro grammar: one unconditional arm, the exact matcher and exactly one
/// `$builder.register(PacketHandlerEntry { .. })?` expansion.
pub(crate) fn builder_registration_macro_shape(
    name: &str,
    tokens: &TokenStream,
) -> Result<BuilderRegistrationMacro, String> {
    if token_stream_contains_macro_repetition(tokens) {
        return Err(format!(
            "registration macro {name} contains a macro repetition"
        ));
    }
    if token_stream_contains_metavariable_macro_invocation(tokens) {
        return Err(format!(
            "registration macro {name} forwards a metavariable macro invocation"
        ));
    }
    let arms = macro_rule_arms(tokens)?;
    let [arm] = arms.as_slice() else {
        return Err(format!(
            "registration macro {name} must have exactly one rule arm"
        ));
    };
    let (builder_metavariable, opcode_metavariable) = builder_registration_macro_matcher(&arm.0)
        .map_err(|error| format!("registration macro {name}: {error}"))?;
    builder_registration_macro_expansion(&arm.1, &builder_metavariable, &opcode_metavariable)
        .map_err(|error| format!("registration macro {name}: {error}"))?;
    Ok(BuilderRegistrationMacro {
        name: name.to_owned(),
        builder_metavariable,
        opcode_metavariable,
    })
}

/// Recover the effective opcode of one `macro!(builder, OpcodeVariant)` statement.
pub(crate) fn builder_registration_macro_invocation_opcode(
    body: &TokenStream,
) -> Result<String, String> {
    let trees: Vec<TokenTree> = body.clone().into_iter().collect();
    let [
        TokenTree::Ident(builder),
        TokenTree::Punct(comma),
        TokenTree::Ident(opcode),
    ] = trees.as_slice()
    else {
        return Err("must be invoked as `macro!(builder, OpcodeVariant)`".to_owned());
    };
    if !ident_is(builder, "builder") || comma.as_char() != ',' {
        return Err("must be invoked as `macro!(builder, OpcodeVariant)`".to_owned());
    }
    Ok(format!("ClientOpcodes :: {}", normalized_ident(opcode)))
}

fn top_level_fat_arrow_count(tokens: &TokenStream) -> usize {
    let trees: Vec<_> = tokens.clone().into_iter().collect();
    trees
        .windows(2)
        .filter(|window| is_punctuation(window.first(), '=') && is_punctuation(window.get(1), '>'))
        .count()
}

fn definition_direct_submission_count(definition: &MacroDefinitionSite) -> usize {
    definition
        .calls
        .iter()
        .filter(|call| {
            is_direct_handler_submission(&call.path, &call.body)
                || (legacy_registry::is_wrapper_macro_path(&call.path)
                    && legacy_registry::is_wrapper_template_entry_expression(&call.body))
        })
        .count()
}

fn module_location(source_path: &Path, module_path: &str) -> String {
    format!("{} ({module_path})", source_path.display())
}

fn collect_macro_item(
    item_macro: &ItemMacro,
    inherited_condition: Option<String>,
    source_path: &Path,
    module_path: &str,
    collection: &mut SourceCollection,
) {
    let location = module_location(source_path, module_path);
    let conditional_context =
        with_conditional_context(inherited_condition, &item_macro.attrs, &location);
    let contains_conditional_tokens = token_stream_mentions_ident(&item_macro.mac.tokens, "cfg")
        || token_stream_mentions_ident(&item_macro.mac.tokens, "cfg_attr");

    if item_macro.mac.path.is_ident("macro_rules") {
        if let Some(name) = &item_macro.ident {
            let normalized_name = normalized_ident(name);
            let handler_capable = macro_definition_may_generate_handler(&TokenMacroDefinition {
                name: normalized_name.clone(),
                body: item_macro.mac.tokens.clone(),
            });
            if handler_capable
                && item_macro
                    .attrs
                    .iter()
                    .any(|attribute| attribute.path().is_ident("macro_export"))
            {
                collection.unsupported_registration_generators.push(format!(
                    "handler-capable macro {normalized_name} uses #[macro_export] in {location}; \
                     registration macros must remain private to the declared handler-registration owner"
                ));
            }
            let calls = token_macro_calls(&item_macro.mac.tokens);
            let canonical_submit_calls = calls
                .iter()
                .filter(|call| is_inventory_submit(&call.path))
                .count();
            let inventory_registration_path_mentions = ["collect", "submit", "__do_submit"]
                .iter()
                .map(|registration_macro| {
                    token_stream_path_count(
                        &item_macro.mac.tokens,
                        &["inventory", registration_macro],
                    )
                })
                .sum::<usize>();
            if inventory_registration_path_mentions != canonical_submit_calls
                || calls.iter().any(|call| {
                    call.path
                        .last()
                        .is_some_and(|segment| is_inventory_registration_macro_name(segment))
                        && !is_inventory_submit(&call.path)
                })
            {
                collection.unsupported_registration_generators.push(format!(
                    "registration macro {} aliases/imports an inventory registration macro in {}; \
                     use only one direct inventory::submit! call in the audited module-level \
                     grammar",
                    name, location
                ));
            }
            collection.definitions.push(MacroDefinitionSite {
                name: normalized_name.clone(),
                handler_capable,
                calls,
                contains_conditional_tokens,
                contains_repetition: token_stream_contains_macro_repetition(&item_macro.mac.tokens),
                rule_arm_count: top_level_fat_arrow_count(&item_macro.mac.tokens),
                conditional_context,
                location,
                module_path: module_path.to_owned(),
                builder_registration: builder_registration_macro_shape(
                    &normalized_name,
                    &item_macro.mac.tokens,
                ),
            });
        }
        return;
    }

    collection.invocations.push(MacroInvocationSite {
        path: path_segments(&item_macro.mac.path),
        body: item_macro.mac.tokens.clone(),
        contains_conditional_tokens,
        conditional_context,
        item_level: true,
        location,
        module_path: module_path.to_owned(),
        enclosing_function: None,
    });
}

fn collect_nested_item_macros(
    item: &Item,
    inherited_condition: Option<String>,
    source_path: &Path,
    module_path: &str,
    collection: &mut SourceCollection,
) {
    let tokens = item.to_token_stream();
    let contains_conditional_tokens = token_stream_mentions_ident(&tokens, "cfg")
        || token_stream_mentions_ident(&tokens, "cfg_attr");
    let location = module_location(source_path, module_path);
    for definition in token_macro_definitions(&tokens)
        .into_iter()
        .filter(macro_definition_may_generate_handler)
    {
        collection.unsupported_registration_generators.push(format!(
            "nested macro_rules! {} may generate a handler registration in {}; \
                 move audited registration macros to module scope",
            definition.name, location
        ));
    }
    for call in token_macro_calls(&tokens) {
        collection.invocations.push(MacroInvocationSite {
            path: call.path,
            body: call.body,
            contains_conditional_tokens,
            conditional_context: inherited_condition.clone(),
            item_level: false,
            location: location.clone(),
            module_path: module_path.to_owned(),
            enclosing_function: match item {
                Item::Fn(function) => Some(normalized_ident(&function.sig.ident)),
                _ => None,
            },
        });
    }
}

pub(crate) fn path_override(attributes: &[Attribute]) -> Result<Option<PathBuf>, String> {
    let mut resolved_path = None;
    for attribute in attributes {
        if attribute.path().is_ident("cfg_attr")
            && token_stream_mentions_ident(&attribute.meta.to_token_stream(), "path")
        {
            return Err(
                "module #[cfg_attr(..., path = ...)] is not allowed; use one unconditional \
                 #[path = \"...\"] attribute"
                    .to_owned(),
            );
        }
        if !attribute.path().is_ident("path") {
            continue;
        }
        if resolved_path.is_some() {
            return Err("module must not declare more than one #[path] attribute".to_owned());
        }
        let Meta::NameValue(name_value) = &attribute.meta else {
            return Err("module #[path] attribute must be a name-value string".to_owned());
        };
        let Expr::Lit(expression) = &name_value.value else {
            return Err("module #[path] value must be a string literal".to_owned());
        };
        let Lit::Str(path) = &expression.lit else {
            return Err("module #[path] value must be a string literal".to_owned());
        };
        resolved_path = Some(PathBuf::from(path.value()));
    }
    Ok(resolved_path)
}

fn resolve_external_module(
    source_path: &Path,
    module_dir: &Path,
    item_mod: &syn::ItemMod,
) -> Result<(PathBuf, PathBuf), String> {
    if let Some(path) = path_override(&item_mod.attrs)? {
        let resolved = source_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(path);
        let parent = resolved.parent().unwrap_or_else(|| Path::new("."));
        // Unlike an ordinary foo.rs mount, #[path] uses the containing
        // directory for implicit child modules. Keep this aligned with the
        // ownership walker and the compiler-oracle cases below.
        let child_dir = parent.to_owned();
        return Ok((resolved, child_dir));
    }

    let module_name = normalized_ident(&item_mod.ident);
    let flat = module_dir.join(format!("{module_name}.rs"));
    let nested = module_dir.join(&module_name).join("mod.rs");
    let source_file = if flat.is_file() {
        flat
    } else if nested.is_file() {
        nested
    } else {
        return Err(format!(
            "cannot resolve module {module_name} declared in {}",
            source_path.display()
        ));
    };
    Ok((source_file, module_dir.join(module_name)))
}

fn collect_items(
    items: &[Item],
    source_path: &Path,
    module_dir: &Path,
    module_path: &str,
    inside_inline_module: bool,
    follow_external_modules: bool,
    inherited_condition: Option<String>,
    collection: &mut SourceCollection,
    file_stack: &mut Vec<PathBuf>,
) -> Result<(), String> {
    for item in items {
        match item {
            Item::Macro(item_macro) => collect_macro_item(
                item_macro,
                inherited_condition.clone(),
                source_path,
                module_path,
                collection,
            ),
            Item::Mod(item_mod) => {
                let child_module_path = format!("{module_path}::{}", item_mod.ident);
                let module_owner = module_location(source_path, &child_module_path);
                let child_condition = with_conditional_context(
                    inherited_condition.clone(),
                    &item_mod.attrs,
                    &module_owner,
                );
                let child_module_dir = module_dir.join(normalized_ident(&item_mod.ident));
                if let Some((_, inline_items)) = &item_mod.content {
                    if path_override(&item_mod.attrs)?.is_some() {
                        return Err(format!(
                            "inline module {} in {} must not use #[path]; move the module to a \
                             separate .rs file before using an explicit path",
                            item_mod.ident,
                            source_path.display()
                        ));
                    }
                    collect_items(
                        inline_items,
                        source_path,
                        &child_module_dir,
                        &child_module_path,
                        true,
                        follow_external_modules,
                        child_condition,
                        collection,
                        file_stack,
                    )?;
                } else if follow_external_modules {
                    if inside_inline_module && path_override(&item_mod.attrs)?.is_some() {
                        return Err(format!(
                            "#[path] module {} in {} is declared inside an inline module; this \
                             closed audit grammar permits #[path] only in file modules",
                            item_mod.ident,
                            source_path.display()
                        ));
                    }
                    let (child_source, resolved_module_dir) =
                        resolve_external_module(source_path, module_dir, item_mod)?;
                    collect_source_file(
                        &child_source,
                        &resolved_module_dir,
                        &child_module_path,
                        child_condition,
                        collection,
                        file_stack,
                    )?;
                }
            }
            _ => collect_nested_item_macros(
                item,
                inherited_condition.clone(),
                source_path,
                module_path,
                collection,
            ),
        }
    }
    Ok(())
}

pub(super) fn collect_source_file(
    source_path: &Path,
    module_dir: &Path,
    module_path: &str,
    inherited_condition: Option<String>,
    collection: &mut SourceCollection,
    file_stack: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let source_path = source_path
        .canonicalize()
        .map_err(|error| format!("cannot resolve {}: {error}", source_path.display()))?;
    if file_stack.contains(&source_path) {
        return Err(format!(
            "recursive Rust module path while reading {}",
            source_path.display()
        ));
    }
    let source = fs::read_to_string(&source_path)
        .map_err(|error| format!("cannot read {}: {error}", source_path.display()))?;
    let alias_violations = registration_alias_violations(&source)?;
    if !alias_violations.is_empty() {
        return Err(format!(
            "{}: {}",
            source_path.display(),
            alias_violations.join("; ")
        ));
    }
    let syntax = syn::parse_file(&source)
        .map_err(|error| format!("cannot parse {}: {error}", source_path.display()))?;
    let file_owner = module_location(&source_path, module_path);
    let file_condition = with_conditional_context(inherited_condition, &syntax.attrs, &file_owner);

    file_stack.push(source_path.clone());
    let result = collect_items(
        &syntax.items,
        &source_path,
        module_dir,
        module_path,
        false,
        true,
        file_condition,
        collection,
        file_stack,
    );
    file_stack.pop();
    result
}

fn discover_registration_macros(
    definitions: &[MacroDefinitionSite],
) -> Result<BTreeSet<String>, String> {
    let mut definitions_by_name = BTreeMap::new();
    for definition in definitions {
        if definitions_by_name
            .insert(definition.name.clone(), definition)
            .is_some()
        {
            return Err(format!(
                "duplicate macro_rules! definition named {}; registration macros must have \
                 crate-unique names for deterministic auditing",
                definition.name
            ));
        }
    }

    // Structural discovery only: a registration macro is a definition whose
    // single unconditional arm expands to exactly one
    // `$builder.register(PacketHandlerEntry { .. })?`. Name allowlists are never
    // used to discover a macro; the discovered set is validated against the
    // closed declaration set afterwards.
    Ok(definitions
        .iter()
        .filter(|definition| definition.builder_registration.is_ok())
        .map(|definition| definition.name.clone())
        .collect())
}

fn classify_registration_sources(
    collection: SourceCollection,
) -> Result<RegistrationSourceReport, String> {
    let registration_names = discover_registration_macros(&collection.definitions)?;
    let mut errors = collection.unsupported_registration_generators.clone();

    // The discovered structural set is validated against the closed declaration
    // set by the repository scan (`check_repository` compares
    // `registration_macro_names` with `EXPECTED_REGISTRATION_MACROS`); a
    // synthetic single-mount source legitimately declares none of them.
    for definition in &collection.definitions {
        if definition_direct_submission_count(definition) > 0 {
            errors.push(format!(
                "registration macro {} in {} still expands through the legacy inventory \
                 submission grammar; a registration macro must expand to exactly one \
                 `builder.register(PacketHandlerEntry {{ .. }})?`",
                definition.name, definition.location
            ));
        }
    }

    for definition in collection.definitions.iter().filter(|definition| {
        definition.handler_capable && !registration_names.contains(&definition.name)
    }) {
        let repetition = if definition.contains_repetition {
            "; it contains a macro repetition, so one PacketHandlerEntry per invocation cannot be proven"
        } else {
            ""
        };
        errors.push(format!(
            "handler-capable macro {} in {} is outside the exact audited registration-macro \
             grammar{repetition}",
            definition.name, definition.location
        ));
    }

    for definition in collection.definitions.iter().filter(|definition| {
        registration_names.contains(&definition.name)
            || EXPECTED_REGISTRATION_MACROS.contains(&definition.name.as_str())
    }) {
        if let Some(context) = &definition.conditional_context {
            errors.push(format!(
                "registration macro {} is conditionally compiled: {context}",
                definition.name
            ));
        }
        if definition.contains_conditional_tokens {
            errors.push(format!(
                "registration macro {} contains cfg/cfg_attr tokens in {}",
                definition.name, definition.location
            ));
        }
        if definition.contains_repetition {
            errors.push(format!(
                "registration macro {} contains a macro repetition in {}; the guard cannot prove \
                 one PacketHandlerEntry per invocation",
                definition.name, definition.location
            ));
        }
        if definition.rule_arm_count != 1 {
            errors.push(format!(
                "registration macro {} has {} rule arms in {}; the guard requires exactly one \
                 unambiguous rule",
                definition.name, definition.rule_arm_count, definition.location
            ));
        }

        match &definition.builder_registration {
            Ok(_) => {
                if definition.module_path != MOVEMENT_TAIL_OWNER_MODULE {
                    errors.push(format!(
                        "builder registration macro {} is defined in {} instead of the movement \
                         tail owner {}; statement registration macros are permitted only in the \
                         tail registrar",
                        definition.name, definition.module_path, MOVEMENT_TAIL_OWNER_MODULE
                    ));
                }
            }
            Err(shape_error) => errors.push(format!(
                "registration macro {} in {} is outside the closed builder registration macro \
                 grammar: {shape_error}",
                definition.name, definition.location
            )),
        }
    }

    let mut direct_submissions = 0usize;
    let mut registration_macro_invocations = 0usize;
    for invocation in &collection.invocations {
        let direct = is_direct_handler_submission(&invocation.path, &invocation.body);
        let via_registration_macro = invocation.path.last().is_some_and(|name| {
            registration_names.contains(name)
                || EXPECTED_REGISTRATION_MACROS.contains(&name.as_str())
        });
        if via_registration_macro {
            if invocation.item_level {
                errors.push(format!(
                    "registration macro {}! must be invoked inside the movement tail registrar \
                     {}::{}, not at module item level in {}",
                    invocation.path.join("::"),
                    MOVEMENT_TAIL_OWNER_MODULE,
                    MOVEMENT_TAIL_REGISTRAR_NAME,
                    invocation.location
                ));
                continue;
            }
            let inside_tail_registrar = invocation.module_path == MOVEMENT_TAIL_OWNER_MODULE
                && invocation.enclosing_function.as_deref() == Some(MOVEMENT_TAIL_REGISTRAR_NAME);
            if !inside_tail_registrar {
                errors.push(format!(
                    "registration macro {}! may be invoked only inside the movement tail \
                     registrar {}::{}; found in {}",
                    invocation.path.join("::"),
                    MOVEMENT_TAIL_OWNER_MODULE,
                    MOVEMENT_TAIL_REGISTRAR_NAME,
                    invocation.location
                ));
                continue;
            }
            if invocation.path.len() != 1 {
                errors.push(format!(
                    "registration macro invocation {} must use its unqualified audited name in {}",
                    invocation.path.join("::"),
                    invocation.location
                ));
            }
            if let Err(argument_error) =
                builder_registration_macro_invocation_opcode(&invocation.body)
            {
                errors.push(format!(
                    "registration macro {}! {argument_error} in {}",
                    invocation.path.join("::"),
                    invocation.location
                ));
            }
            if let Some(context) = &invocation.conditional_context {
                errors.push(format!(
                    "handler registration {}! is conditionally compiled: {context}",
                    invocation.path.join("::")
                ));
            }
            if invocation.contains_conditional_tokens {
                errors.push(format!(
                    "handler registration {}! contains cfg/cfg_attr tokens in {}",
                    invocation.path.join("::"),
                    invocation.location
                ));
            }
            registration_macro_invocations += 1;
            continue;
        }
        if !invocation.item_level
            && (invocation
                .path
                .last()
                .is_some_and(|name| is_inventory_registration_macro_name(name))
                || invocation.path.last().is_some_and(|name| name == "include")
                || legacy_registry::is_wrapper_macro_path(&invocation.path)
                || token_stream_mentions_inventory_registration_path(&invocation.body)
                || macro_call_mentions_handler_entry(&invocation.body))
        {
            errors.push(format!(
                "handler-capable macro {}! appears inside a block/item body in {}; registration \
                 grammar is allowed only at module item level",
                invocation.path.join("::"),
                invocation.location
            ));
            continue;
        }
        if invocation.item_level && !direct {
            errors.push(format!(
                "unsupported item-level macro {}! in {}; it could generate unaudited handler \
                 source",
                invocation.path.join("::"),
                invocation.location
            ));
        }
        if !direct {
            continue;
        }

        direct_submissions += 1;
        let display_name = invocation
            .path
            .last()
            .map(String::as_str)
            .unwrap_or("<unknown>");
        if let Some(context) = &invocation.conditional_context {
            errors.push(format!(
                "handler registration {display_name}! is conditionally compiled: {context}"
            ));
        }
        if invocation.contains_conditional_tokens {
            errors.push(format!(
                "handler registration {display_name}! contains cfg/cfg_attr tokens in {}",
                invocation.location
            ));
        }
    }

    if errors.is_empty() {
        Ok(RegistrationSourceReport {
            direct_submissions,
            builder_entries: 0,
            builder_registrars: 0,
            registration_macro_invocations,
            registration_macro_names: registration_names,
        })
    } else {
        Err(errors.join("\n"))
    }
}

pub(crate) fn analyze_handler_mounts(
    mounts: &[WorkspaceSourceMount],
    owners: &[CapabilityOwner],
) -> Result<RegistrationSourceReport, String> {
    let mut collection = SourceCollection::default();
    let mut builder_entries = 0;
    let mut builder_registrars = 0;
    for mount in mounts
        .iter()
        .filter(|mount| owners.iter().any(|owner| owner.package == mount.package))
    {
        let owner_contexts: Vec<_> = mount
            .contexts
            .iter()
            .filter(|context| {
                owners
                    .iter()
                    .any(|owner| owner.owns_module(&mount.package, &context.logical_module_path))
            })
            .collect();
        if owner_contexts.is_empty() {
            continue;
        }
        if owner_contexts.len() != mount.contexts.len() || owner_contexts.len() != 1 {
            return Err(format!(
                "registration source {} has duplicate or mixed logical ownership: {:?}",
                mount.source_path.display(),
                mount
                    .contexts
                    .iter()
                    .map(|context| &context.logical_module_path)
                    .collect::<Vec<_>>()
            ));
        }
        let context = owner_contexts[0];
        if !context.production_possible {
            // A cfg(test)-only mount cannot register a production handler. Its
            // PacketHandlerEntry constructions are fixture data, not ownership,
            // so the production grammar and the snapshot counters skip them.
            continue;
        }
        let registrar = analyze_owner_source_with_contracts(
            &mount.package,
            &context.logical_module_path,
            &mount.source_path,
            &mount.source,
            DIRECT_REGISTRAR_CONTRACTS,
        )?;
        if registrar.registrar_count != 0
            && (!context.production_possible || !context.test_possible || !context.cfg.is_empty())
        {
            return Err(format!(
                "direct registrar in {} must be mounted unconditionally for production and tests",
                mount.source_path.display()
            ));
        }
        builder_entries += registrar.entries;
        builder_registrars += registrar.registrar_count;
        let alias_violations = registration_alias_violations(&mount.source)?;
        if !alias_violations.is_empty() {
            return Err(format!(
                "{}: {}",
                mount.source_path.display(),
                alias_violations.join("; ")
            ));
        }
        let syntax = syn::parse_file(&mount.source)
            .map_err(|error| format!("cannot parse {}: {error}", mount.source_path.display()))?;
        let inherited_condition = (!context.cfg.is_empty()).then(|| {
            format!(
                "logical module {} in {} is conditionally mounted by {:?}",
                context.logical_module_path,
                mount.source_path.display(),
                context.cfg
            )
        });
        let file_condition = with_conditional_context(
            inherited_condition,
            &syntax.attrs,
            &module_location(&mount.source_path, &context.logical_module_path),
        );
        let module_dir = mount
            .source_path
            .parent()
            .ok_or_else(|| format!("{} has no parent", mount.source_path.display()))?;
        collect_items(
            &syntax.items,
            &mount.source_path,
            module_dir,
            &context.logical_module_path,
            false,
            false,
            file_condition,
            &mut collection,
            &mut Vec::new(),
        )?;
    }
    let mut report = classify_registration_sources(collection)?;
    report.builder_entries = builder_entries;
    report.builder_registrars = builder_registrars;
    Ok(report)
}

#[cfg(test)]
pub(crate) fn analyze_inline_source(source: &str) -> Result<RegistrationSourceReport, String> {
    analyze_inline_source_at_module(source, "crate")
}

/// Same as [`analyze_inline_source`] with an explicit logical module, so a
/// synthetic source can exercise the movement tail owner grammar.
#[cfg(test)]
pub(crate) fn analyze_inline_source_at_module(
    source: &str,
    module_path: &str,
) -> Result<RegistrationSourceReport, String> {
    let alias_violations = registration_alias_violations(source)?;
    if !alias_violations.is_empty() {
        return Err(alias_violations.join("; "));
    }
    let syntax = syn::parse_file(source)
        .map_err(|error| format!("cannot parse synthetic source: {error}"))?;
    let mut collection = SourceCollection::default();
    let source_path = Path::new("<synthetic>");
    let file_condition = with_conditional_context(None, &syntax.attrs, "synthetic crate source");
    collect_items(
        &syntax.items,
        source_path,
        Path::new("."),
        module_path,
        false,
        true,
        file_condition,
        &mut collection,
        &mut Vec::new(),
    )?;
    classify_registration_sources(collection)
}

/// The closed declaration set the repository scan enforces on the structurally
/// discovered builder registration macros.
#[cfg(test)]
pub(crate) fn validate_registration_macro_declaration_set(
    names: &BTreeSet<String>,
) -> Result<(), String> {
    let expected: BTreeSet<String> = EXPECTED_REGISTRATION_MACROS
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    if names != &expected {
        return Err(format!(
            "builder registration macro grammar changed: expected {expected:?}, actual {names:?}; \
             registration macros are discovered structurally from their single \
             `$builder.register(PacketHandlerEntry {{ .. }})?` expansion, so audit the expansion \
             shape before updating the guard"
        ));
    }
    Ok(())
}
