// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Source and ownership audit for linked handler registrations.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use proc_macro2::{TokenStream, TokenTree};
use quote::ToTokens;
use syn::visit::Visit;
use syn::{Attribute, Expr, Item, ItemMacro, Lit, Meta, UseTree};

use crate::module_policy::CapabilityOwner;
use crate::ownership::WorkspaceSourceMount;

mod analysis;
mod composer;
pub(crate) use self::analysis::*;
mod direct_builder;
mod legacy_registry;
mod local_inventory;
pub(crate) use composer::validate_composition_mounts;
#[cfg(test)]
pub(crate) use composer::validate_composition_mounts_with_contracts;
#[cfg(test)]
pub(crate) use direct_builder::{
    ACCOUNT_DATA_REGISTRAR, APPLICATION_GROUP_REGISTRAR, ARENA_TEAM_REGISTRAR, BANK_REGISTRAR,
    BATTLE_PET_REGISTRAR, BATTLEGROUND_REGISTRAR, BATTLENET_REGISTRAR, CALENDAR_REGISTRAR,
    CHARACTER_ACCOUNT_REGISTRAR, CHARACTER_QUERY_REGISTRAR, CHARACTER_REGISTRAR, CHAT_REGISTRAR,
    CLIENT_STATE_REGISTRAR, COLLECTIONS_REGISTRAR, COMBAT_REGISTRAR, CORPSE_REGISTRAR,
    DATA_SERVICE_REGISTRAR, DUNGEON_FINDING_REGISTRAR, DirectRegistrarContract,
    EQUIPMENT_SET_USE_REGISTRAR, GAMEOBJECT_REGISTRAR, GUILD_BANK_REGISTRAR, GUILD_REGISTRAR,
    INSTANCES_REGISTRAR, INVENTORY_REGISTRAR, LOOT_REGISTRAR, MOVEMENT_REGISTRAR,
    MOVEMENT_TAIL_REGISTRAR, NPC_REGISTRAR, PLAYER_REGISTRAR, QUEST_QUERY_REGISTRAR,
    QUEST_REGISTRAR, REPUTATION_REGISTRAR, RegistrarFacadeContract, RegistrarReport,
    SOCIAL_CONTACTS_REGISTRAR, SOCIAL_GROUP_REGISTRAR, SOCIAL_INSPECT_REGISTRAR, SPELL_REGISTRAR,
    SUPPORT_REGISTRAR, TALENT_REGISTRAR, TRADE_REGISTRAR, TRAINER_REGISTRAR, TRAVEL_REGISTRAR,
    VEHICLE_REGISTRAR, VOID_STORAGE_REGISTRAR, analyze_contract_source, analyze_owner_source,
    unowned_entry_literal_violation,
};
pub(crate) use direct_builder::{
    DIRECT_REGISTRAR_CONTRACTS, MOVEMENT_TAIL_OWNER_MODULE, MOVEMENT_TAIL_REGISTRAR_NAME,
    analyze_owner_source_with_contracts,
};
pub(crate) use local_inventory::{
    data_module_alias_violations, inventory_dependency_packages, registration_alias_violations,
    registration_alias_violations_with_context,
};

/// Registration macros the repository is expected to expand.
///
/// #1263 F5 moved the inert movement-ack family (`Move*Ack`,
/// `MoveRemoveMovementForces`, `MoveSeamlessTransferComplete`,
/// `MoveSetAdvFly*`) out of `wow-world`'s local
/// `register_unhandled_threadsafe_null_handler!` and into the explicit
/// `register_client_state_handlers_like_cpp` registrar of
/// `wow-world-application`; the expansion shape is now a direct
/// `builder.register` per opcode, so the macro is no longer part of the
/// grammar. Review this list again before adding another registry macro.
///
/// #1263 F5 also moved the chat family to
/// `wow-world-social::register_chat_handlers_like_cpp`. The channel-command
/// registrations that `wow-world` previously expanded through
/// `register_chat_channel_command_handler!` /
/// `register_chat_channel_player_command_handler!` are now direct
/// `builder.register` entries in `crates/wow-world-social/src/chat_handlers.rs`
/// (audited by the `SocialChat` direct-registrar contract), so those two
/// macros are retired from the grammar.
///
/// The #1263 F5 tail relocated the three remaining statement macros into the
/// `wow-world-application` movement tail registrar (in `wow-world-entities` since
/// #1363 slice A1) and changed their expansion
/// from the legacy `inventory::submit!` wrapper to exactly one
/// `$builder.register(PacketHandlerEntry { .. })?`. They are discovered
/// *structurally* (one unconditional arm with the matcher
/// `($builder:ident, $opcode:ident)` and that single expansion), the discovered
/// set must equal this closed declaration set, their definitions must live in
/// `crate::movement_handlers::tail_registrations`, and their invocations are
/// permitted only inside `register_movement_tail_handlers_like_cpp`. No other
/// builder registration macro may exist anywhere in the scanned sources.
pub(crate) const EXPECTED_REGISTRATION_MACROS: &[&str] = &[
    "register_move",
    "register_movement_ack_message",
    "register_movement_speed_ack",
];

#[derive(Clone, Debug)]
struct TokenMacroCall {
    path: Vec<String>,
    body: TokenStream,
}

#[derive(Clone, Debug)]
struct TokenMacroDefinition {
    name: String,
    body: TokenStream,
}

#[derive(Clone, Debug)]
struct MacroDefinitionSite {
    name: String,
    calls: Vec<TokenMacroCall>,
    handler_capable: bool,
    contains_conditional_tokens: bool,
    contains_repetition: bool,
    rule_arm_count: usize,
    conditional_context: Option<String>,
    location: String,
    module_path: String,
    /// The structurally validated builder registration macro shape, if any.
    builder_registration: Result<BuilderRegistrationMacro, String>,
}

#[derive(Clone, Debug)]
struct MacroInvocationSite {
    path: Vec<String>,
    body: TokenStream,
    contains_conditional_tokens: bool,
    conditional_context: Option<String>,
    item_level: bool,
    location: String,
    module_path: String,
    /// The function this invocation appears in, when it is inside one.
    enclosing_function: Option<String>,
}

#[derive(Default)]
struct SourceCollection {
    definitions: Vec<MacroDefinitionSite>,
    invocations: Vec<MacroInvocationSite>,
    unsupported_registration_generators: Vec<String>,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct RegistrationSourceReport {
    pub(crate) direct_submissions: usize,
    pub(crate) builder_entries: usize,
    /// How many of the finite direct-owner registrars this scan recognized.
    ///
    /// Only the repository scan can require the complete contract set: a
    /// synthetic or single-owner mount legitimately contains none of them.
    pub(crate) builder_registrars: usize,
    pub(crate) registration_macro_invocations: usize,
    pub(crate) registration_macro_names: BTreeSet<String>,
}

impl RegistrationSourceReport {
    pub(crate) fn represented_entries(&self) -> usize {
        self.direct_submissions + self.builder_entries + self.registration_macro_invocations
    }
}

fn conditional_attribute_name(attributes: &[Attribute]) -> Option<&'static str> {
    attributes.iter().find_map(|attribute| {
        if attribute.path().is_ident("cfg") {
            Some("cfg")
        } else if attribute.path().is_ident("cfg_attr") {
            Some("cfg_attr")
        } else {
            None
        }
    })
}

fn with_conditional_context(
    inherited: Option<String>,
    attributes: &[Attribute],
    owner: &str,
) -> Option<String> {
    inherited.or_else(|| {
        conditional_attribute_name(attributes)
            .map(|attribute| format!("{owner} is guarded by #[{attribute}(...)]"))
    })
}

fn normalized_ident(ident: &proc_macro2::Ident) -> String {
    let raw = ident.to_string();
    raw.strip_prefix("r#").unwrap_or(&raw).to_owned()
}

fn ident_is(ident: &proc_macro2::Ident, expected: &str) -> bool {
    normalized_ident(ident) == expected
}

fn token_stream_mentions_ident(tokens: &TokenStream, expected: &str) -> bool {
    tokens.clone().into_iter().any(|token| match token {
        TokenTree::Ident(ident) => ident_is(&ident, expected),
        TokenTree::Group(group) => token_stream_mentions_ident(&group.stream(), expected),
        TokenTree::Punct(_) | TokenTree::Literal(_) => false,
    })
}

fn token_stream_mentions_path(tokens: &TokenStream, expected: &[&str]) -> bool {
    let trees: Vec<_> = tokens.clone().into_iter().collect();
    for index in 0..trees.len() {
        let Some(TokenTree::Ident(first)) = trees.get(index) else {
            continue;
        };
        if expected
            .first()
            .is_none_or(|segment| !ident_is(first, segment))
        {
            continue;
        }
        let mut cursor = index + 1;
        let mut matched = true;
        for segment in &expected[1..] {
            if !is_punctuation(trees.get(cursor), ':')
                || !is_punctuation(trees.get(cursor + 1), ':')
            {
                matched = false;
                break;
            }
            let Some(TokenTree::Ident(actual)) = trees.get(cursor + 2) else {
                matched = false;
                break;
            };
            if !ident_is(actual, segment) {
                matched = false;
                break;
            }
            cursor += 3;
        }
        if matched && !expected.is_empty() {
            return true;
        }
    }
    trees.into_iter().any(|tree| match tree {
        TokenTree::Group(group) => token_stream_mentions_path(&group.stream(), expected),
        _ => false,
    })
}

fn token_stream_path_count(tokens: &TokenStream, expected: &[&str]) -> usize {
    let trees: Vec<_> = tokens.clone().into_iter().collect();
    let mut count = 0usize;
    for index in 0..trees.len() {
        let Some(TokenTree::Ident(first)) = trees.get(index) else {
            continue;
        };
        if expected
            .first()
            .is_none_or(|segment| !ident_is(first, segment))
        {
            continue;
        }
        let mut cursor = index + 1;
        let mut matched = !expected.is_empty();
        for segment in &expected[1..] {
            if !is_punctuation(trees.get(cursor), ':')
                || !is_punctuation(trees.get(cursor + 1), ':')
            {
                matched = false;
                break;
            }
            let Some(TokenTree::Ident(actual)) = trees.get(cursor + 2) else {
                matched = false;
                break;
            };
            if !ident_is(actual, segment) {
                matched = false;
                break;
            }
            cursor += 3;
        }
        count += usize::from(matched);
    }
    count
        + trees
            .into_iter()
            .map(|tree| match tree {
                TokenTree::Group(group) => token_stream_path_count(&group.stream(), expected),
                _ => 0,
            })
            .sum::<usize>()
}

fn is_inventory_registration_macro_name(name: &str) -> bool {
    matches!(name, "collect" | "submit" | "__do_submit")
}

fn token_stream_mentions_inventory_registration_path(tokens: &TokenStream) -> bool {
    ["collect", "submit", "__do_submit"]
        .iter()
        .any(|name| token_stream_mentions_path(tokens, &["inventory", name]))
}

fn token_tree_mentions_inventory_registration_name(tree: &TokenTree) -> bool {
    match tree {
        TokenTree::Ident(ident) => is_inventory_registration_macro_name(&normalized_ident(ident)),
        TokenTree::Group(group) => group
            .stream()
            .into_iter()
            .any(|nested| token_tree_mentions_inventory_registration_name(&nested)),
        TokenTree::Punct(_) | TokenTree::Literal(_) => false,
    }
}

fn token_stream_contains_registration_macro_import(tokens: &TokenStream) -> bool {
    let trees: Vec<_> = tokens.clone().into_iter().collect();
    for (index, tree) in trees.iter().enumerate() {
        let TokenTree::Ident(ident) = tree else {
            continue;
        };
        if !ident_is(ident, "use") {
            continue;
        }
        if trees[index + 1..]
            .iter()
            .take_while(|candidate| !is_punctuation(Some(candidate), ';'))
            .any(token_tree_mentions_inventory_registration_name)
        {
            return true;
        }
    }
    trees.into_iter().any(|tree| match tree {
        TokenTree::Group(group) => token_stream_contains_registration_macro_import(&group.stream()),
        _ => false,
    })
}

fn is_punctuation(token: Option<&TokenTree>, expected: char) -> bool {
    matches!(token, Some(TokenTree::Punct(punctuation)) if punctuation.as_char() == expected)
}

fn collect_token_macro_calls(tokens: &TokenStream, calls: &mut Vec<TokenMacroCall>) {
    let trees: Vec<_> = tokens.clone().into_iter().collect();

    for token in &trees {
        if let TokenTree::Group(group) = token {
            collect_token_macro_calls(&group.stream(), calls);
        }
    }

    for index in 0..trees.len() {
        let TokenTree::Ident(first_segment) = &trees[index] else {
            continue;
        };
        if index >= 3
            && is_punctuation(trees.get(index - 2), ':')
            && is_punctuation(trees.get(index - 1), ':')
            && matches!(trees.get(index - 3), Some(TokenTree::Ident(_)))
        {
            continue;
        }
        let mut path = vec![normalized_ident(first_segment)];
        let mut cursor = index + 1;
        while is_punctuation(trees.get(cursor), ':') && is_punctuation(trees.get(cursor + 1), ':') {
            let Some(TokenTree::Ident(segment)) = trees.get(cursor + 2) else {
                break;
            };
            path.push(normalized_ident(segment));
            cursor += 3;
        }
        if !is_punctuation(trees.get(cursor), '!') {
            continue;
        }
        let Some(TokenTree::Group(body)) = trees.get(cursor + 1) else {
            continue;
        };
        calls.push(TokenMacroCall {
            path,
            body: body.stream(),
        });
    }
}

fn token_macro_calls(tokens: &TokenStream) -> Vec<TokenMacroCall> {
    let mut calls = Vec::new();
    collect_token_macro_calls(tokens, &mut calls);
    calls
}

fn collect_token_macro_definitions(
    tokens: &TokenStream,
    definitions: &mut Vec<TokenMacroDefinition>,
) {
    let trees: Vec<_> = tokens.clone().into_iter().collect();
    for token in &trees {
        if let TokenTree::Group(group) = token {
            collect_token_macro_definitions(&group.stream(), definitions);
        }
    }

    for window in trees.windows(4) {
        let [
            TokenTree::Ident(macro_rules),
            TokenTree::Punct(bang),
            TokenTree::Ident(name),
            TokenTree::Group(body),
        ] = window
        else {
            continue;
        };
        if ident_is(macro_rules, "macro_rules") && bang.as_char() == '!' {
            definitions.push(TokenMacroDefinition {
                name: normalized_ident(name),
                body: body.stream(),
            });
        }
    }
}

fn token_macro_definitions(tokens: &TokenStream) -> Vec<TokenMacroDefinition> {
    let mut definitions = Vec::new();
    collect_token_macro_definitions(tokens, &mut definitions);
    definitions
}

fn token_stream_may_generate_handler(tokens: &TokenStream) -> bool {
    EXPECTED_REGISTRATION_MACROS
        .iter()
        .any(|expected| token_stream_mentions_ident(tokens, expected))
        || token_stream_mentions_ident(tokens, "PacketHandlerEntry")
        || token_stream_mentions_inventory_registration_path(tokens)
        || token_stream_contains_registration_macro_import(tokens)
        || (token_stream_mentions_ident(tokens, "inventory")
            && ["collect", "submit", "__do_submit"]
                .iter()
                .any(|name| token_stream_mentions_ident(tokens, name)))
        || token_stream_mentions_ident(tokens, "mod")
        || token_stream_mentions_ident(tokens, "macro_rules")
        || token_stream_contains_metavariable_macro_invocation(tokens)
        || token_macro_calls(tokens).iter().any(|call| {
            call.path
                .last()
                .is_some_and(|name| is_inventory_registration_macro_name(name))
                || call.path.last().is_some_and(|name| name == "include")
                || is_registration_macro_invocation(&call.path)
        })
}

fn macro_definition_may_generate_handler(definition: &TokenMacroDefinition) -> bool {
    EXPECTED_REGISTRATION_MACROS
        .iter()
        .any(|expected| definition.name == *expected)
        || token_stream_may_generate_handler(&definition.body)
}

fn inventory_tree_can_alias_registration_macro(tree: &UseTree) -> bool {
    match tree {
        UseTree::Path(path) => {
            is_inventory_registration_macro_name(&normalized_ident(&path.ident))
                || inventory_tree_can_alias_registration_macro(&path.tree)
        }
        UseTree::Name(name) => {
            ident_is(&name.ident, "inventory")
                || is_inventory_registration_macro_name(&normalized_ident(&name.ident))
        }
        UseTree::Rename(_) | UseTree::Glob(_) => true,
        UseTree::Group(group) => group
            .items
            .iter()
            .any(inventory_tree_can_alias_registration_macro),
    }
}

fn use_tree_can_alias_inventory_submit(tree: &UseTree) -> bool {
    match tree {
        UseTree::Path(path) if ident_is(&path.ident, "inventory") => {
            inventory_tree_can_alias_registration_macro(&path.tree)
        }
        UseTree::Path(path) => {
            is_inventory_registration_macro_name(&normalized_ident(&path.ident))
                || use_tree_can_alias_inventory_submit(&path.tree)
        }
        UseTree::Name(name) => {
            ident_is(&name.ident, "inventory")
                || is_inventory_registration_macro_name(&normalized_ident(&name.ident))
        }
        UseTree::Rename(rename) => {
            ident_is(&rename.ident, "inventory")
                || ident_is(&rename.rename, "inventory")
                || is_inventory_registration_macro_name(&normalized_ident(&rename.ident))
                || is_inventory_registration_macro_name(&normalized_ident(&rename.rename))
        }
        UseTree::Group(group) => group.items.iter().any(use_tree_can_alias_inventory_submit),
        UseTree::Glob(_) => false,
    }
}

fn use_tree_can_alias_expected_registration_macro(tree: &UseTree) -> bool {
    match tree {
        UseTree::Path(path) => use_tree_can_alias_expected_registration_macro(&path.tree),
        UseTree::Name(name) => {
            EXPECTED_REGISTRATION_MACROS
                .iter()
                .any(|expected| ident_is(&name.ident, expected))
                || legacy_registry::is_wrapper_macro_name(&name.ident)
        }
        UseTree::Rename(rename) => {
            EXPECTED_REGISTRATION_MACROS.iter().any(|expected| {
                ident_is(&rename.ident, expected) || ident_is(&rename.rename, expected)
            }) || legacy_registry::is_wrapper_macro_name(&rename.ident)
                || legacy_registry::is_wrapper_macro_name(&rename.rename)
        }
        UseTree::Group(group) => group
            .items
            .iter()
            .any(use_tree_can_alias_expected_registration_macro),
        UseTree::Glob(_) => false,
    }
}

pub(crate) fn handler_capable_macro_definitions(
    source_path: &Path,
    source: &str,
) -> Result<Vec<String>, String> {
    let tokens: TokenStream = source
        .parse()
        .map_err(|error| format!("cannot tokenize {}: {error}", source_path.display()))?;
    let mut definitions: Vec<_> = token_macro_definitions(&tokens)
        .into_iter()
        .filter(macro_definition_may_generate_handler)
        .map(|definition| definition.name)
        .collect();
    definitions.sort();
    definitions.dedup();
    Ok(definitions)
}

pub(crate) fn handler_capable_macro_invocations(
    source_path: &Path,
    source: &str,
) -> Result<Vec<String>, String> {
    let tokens: TokenStream = source
        .parse()
        .map_err(|error| format!("cannot tokenize {}: {error}", source_path.display()))?;
    let mut invocations: Vec<_> = token_macro_calls(&tokens)
        .into_iter()
        .filter(|call| {
            is_registration_macro_invocation(&call.path)
                || token_stream_may_generate_handler(&call.body)
        })
        .map(|call| call.path.join("::"))
        .collect();
    invocations.sort();
    invocations.dedup();
    Ok(invocations)
}

pub(crate) fn inventory_registration_macro_fingerprints(
    source_path: &Path,
    source: &str,
) -> Result<Vec<String>, String> {
    let tokens: TokenStream = source
        .parse()
        .map_err(|error| format!("cannot tokenize {}: {error}", source_path.display()))?;
    let mut fingerprints: Vec<_> = token_macro_calls(&tokens)
        .into_iter()
        .filter(|call| {
            call.path
                .last()
                .is_some_and(|name| is_inventory_registration_macro_name(name))
        })
        .map(|call| format!("{}!{{{}}}", call.path.join("::"), call.body.to_string()))
        .collect();
    fingerprints.sort();
    Ok(fingerprints)
}

#[derive(Default)]
struct ExportedMacroCollector {
    names: Vec<String>,
    invalid: Vec<String>,
}

impl<'ast> Visit<'ast> for ExportedMacroCollector {
    fn visit_item_macro(&mut self, item: &'ast ItemMacro) {
        if item
            .attrs
            .iter()
            .any(|attribute| attribute.path().is_ident("macro_export"))
        {
            if item.mac.path.is_ident("macro_rules") {
                if let Some(name) = &item.ident {
                    self.names.push(normalized_ident(name));
                } else {
                    self.invalid
                        .push("#[macro_export] macro_rules! without a name".to_owned());
                }
            } else {
                self.invalid.push(format!(
                    "#[macro_export] is attached to unsupported item macro {}",
                    item.mac.path.to_token_stream()
                ));
            }
        }
        syn::visit::visit_item_macro(self, item);
    }
}

pub(crate) fn exported_macro_names(
    source_path: &Path,
    source: &str,
) -> Result<Vec<String>, String> {
    let syntax = syn::parse_file(source)
        .map_err(|error| format!("cannot parse {}: {error}", source_path.display()))?;
    let mut collector = ExportedMacroCollector::default();
    collector.visit_file(&syntax);
    if !collector.invalid.is_empty() {
        return Err(format!(
            "{} has invalid macro export grammar: {}",
            source_path.display(),
            collector.invalid.join("; ")
        ));
    }
    collector.names.sort();
    if collector.names.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(format!(
            "{} exports a duplicate macro name",
            source_path.display()
        ));
    }
    Ok(collector.names)
}

pub(crate) fn include_macro_bodies(
    source_path: &Path,
    source: &str,
) -> Result<Vec<String>, String> {
    let tokens: TokenStream = source
        .parse()
        .map_err(|error| format!("cannot tokenize {}: {error}", source_path.display()))?;
    let mut bodies: Vec<_> = token_macro_calls(&tokens)
        .into_iter()
        .filter(|call| call.path.last().is_some_and(|name| name == "include"))
        .map(|call| call.body.to_string())
        .collect();
    bodies.sort();
    Ok(bodies)
}

pub(crate) fn analyze_registration_syntax_outside_handlers(
    source_path: &Path,
    source: &str,
    allow_local_data_module: bool,
) -> Result<(), String> {
    // Tokenize the complete source without evaluating cfg predicates. This is
    // intentionally independent of rustc's active target/profile so an
    // otherwise invisible #[cfg(...)] registration is still audited.
    let tokens: TokenStream = source
        .parse()
        .map_err(|error| format!("cannot tokenize {}: {error}", source_path.display()))?;
    let mut violations =
        registration_alias_violations_with_context(source, allow_local_data_module)?
            .into_iter()
            .map(|violation| format!("{} {violation}", source_path.display()))
            .collect::<Vec<_>>();
    if token_stream_mentions_ident(&tokens, "PacketHandlerEntry") {
        if let Some(violation) = direct_builder::unowned_entry_literal_violation(source)? {
            violations.push(format!("{} {violation}", source_path.display()));
        }
    }
    let syntax = syn::parse_file(source)
        .map_err(|error| format!("cannot parse {}: {error}", source_path.display()))?;
    violations.extend(legacy_registry::retired_bridge_violations(
        source_path,
        &tokens,
        &syntax,
    ));
    for call in token_macro_calls(&tokens) {
        if call.path.last().is_some_and(|name| name == "include") {
            violations.push(format!(
                "{} uses include! outside the declared handler-registration owner; included source could hide a handler \
                 registration",
                source_path.display()
            ));
        } else if call
            .path
            .last()
            .is_some_and(|name| is_inventory_registration_macro_name(name))
        {
            violations.push(format!(
                "{} invokes inventory registration macro {}! outside the declared handler-registration owner; all \
                 production submissions belong to the audited handler owner",
                source_path.display(),
                call.path.join("::")
            ));
        } else if token_stream_mentions_inventory_registration_path(&call.body) {
            violations.push(format!(
                "{} passes an inventory registration path through macro {}! outside \
                 the declared handler-registration owner; registration forwarders are outside the audited grammar",
                source_path.display(),
                call.path.join("::")
            ));
        } else if macro_call_mentions_handler_entry(&call.body) {
            violations.push(format!(
                "{} contains a macro call mentioning PacketHandlerEntry outside the declared handler-registration owner",
                source_path.display()
            ));
        } else if token_stream_may_generate_handler(&call.body) {
            violations.push(format!(
                "{} passes handler-capable source tokens through macro {}! outside \
                 the declared handler-registration owner; source-generating macro calls are outside the audited grammar",
                source_path.display(),
                call.path.join("::")
            ));
        } else if is_registration_macro_invocation(&call.path) {
            violations.push(format!(
                "{} invokes audited handler registration macro {}! outside the declared handler-registration owner",
                source_path.display(),
                call.path.join("::")
            ));
        }
    }
    violations.sort();
    violations.dedup();

    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations.join("\n"))
    }
}

#[cfg(test)]
pub(crate) fn reject_registration_syntax_outside_handlers(
    source_path: &Path,
    source: &str,
) -> Result<(), String> {
    analyze_registration_syntax_outside_handlers(source_path, source, false)
}

fn path_segments(path: &syn::Path) -> Vec<String> {
    path.segments
        .iter()
        .map(|segment| normalized_ident(&segment.ident))
        .collect()
}

fn is_direct_handler_submission(path: &[String], body: &TokenStream) -> bool {
    is_inventory_submit(path)
        || (legacy_registry::is_wrapper_macro_path(path)
            && legacy_registry::is_wrapper_entry_expression(body))
}

fn is_inventory_submit(path: &[String]) -> bool {
    path == ["inventory", "submit"]
}

fn macro_call_mentions_handler_entry(body: &TokenStream) -> bool {
    token_stream_mentions_ident(body, "PacketHandlerEntry")
}

fn is_registration_macro_invocation(path: &[String]) -> bool {
    legacy_registry::is_wrapper_macro_name_path(path)
        || path.last().is_some_and(|name| {
            EXPECTED_REGISTRATION_MACROS
                .iter()
                .any(|expected| name == expected)
        })
}

fn token_stream_contains_macro_repetition(tokens: &TokenStream) -> bool {
    let trees: Vec<_> = tokens.clone().into_iter().collect();
    if trees.windows(3).any(|window| {
        is_punctuation(window.first(), '$')
            && matches!(window.get(1), Some(TokenTree::Group(_)))
            && matches!(
                window.get(2),
                Some(TokenTree::Punct(punctuation))
                    if matches!(punctuation.as_char(), '*' | '+' | '?')
            )
    }) {
        return true;
    }
    trees.into_iter().any(|tree| match tree {
        TokenTree::Group(group) => token_stream_contains_macro_repetition(&group.stream()),
        _ => false,
    })
}

fn token_stream_contains_metavariable_macro_invocation(tokens: &TokenStream) -> bool {
    let trees: Vec<_> = tokens.clone().into_iter().collect();
    if trees.windows(3).any(|window| {
        is_punctuation(window.first(), '$')
            && matches!(window.get(1), Some(TokenTree::Ident(_)))
            && is_punctuation(window.get(2), '!')
    }) {
        return true;
    }
    trees.into_iter().any(|tree| match tree {
        TokenTree::Group(group) => {
            token_stream_contains_metavariable_macro_invocation(&group.stream())
        }
        _ => false,
    })
}

fn token_is_punct(token: Option<&TokenTree>, expected: char) -> bool {
    matches!(token, Some(TokenTree::Punct(punctuation)) if punctuation.as_char() == expected)
}

/// Split a `macro_rules!` body into its `matcher => expansion` arms.
fn macro_rule_arms(tokens: &TokenStream) -> Result<Vec<(TokenStream, TokenStream)>, String> {
    let trees: Vec<TokenTree> = tokens.clone().into_iter().collect();
    let mut arms = Vec::new();
    let mut index = 0usize;
    while index < trees.len() {
        let Some(TokenTree::Group(matcher)) = trees.get(index) else {
            return Err(format!(
                "unexpected token {:?} where a macro rule matcher was expected",
                trees[index]
            ));
        };
        index += 1;
        if !token_is_punct(trees.get(index), '=') || !token_is_punct(trees.get(index + 1), '>') {
            return Err("macro rule arm is missing its `=>`".to_owned());
        }
        index += 2;
        let Some(TokenTree::Group(expansion)) = trees.get(index) else {
            return Err("macro rule arm is missing its expansion block".to_owned());
        };
        index += 1;
        if token_is_punct(trees.get(index), ';') || token_is_punct(trees.get(index), ',') {
            index += 1;
        }
        arms.push((matcher.stream(), expansion.stream()));
    }
    Ok(arms)
}

/// The exact matcher `($builder:ident, $opcode:ident)`.
fn builder_registration_macro_matcher(matcher: &TokenStream) -> Result<(String, String), String> {
    let trees: Vec<TokenTree> = matcher.clone().into_iter().collect();
    let expected = "the matcher must be exactly `($builder:ident, $opcode:ident)`";
    let [
        dollar,
        builder,
        colon,
        builder_fragment,
        comma,
        dollar2,
        opcode,
        colon2,
        opcode_fragment,
    ] = trees.as_slice()
    else {
        return Err(expected.to_owned());
    };
    let (TokenTree::Punct(dollar), TokenTree::Ident(builder), TokenTree::Punct(colon)) =
        (dollar, builder, colon)
    else {
        return Err(expected.to_owned());
    };
    let (TokenTree::Ident(builder_fragment), TokenTree::Punct(comma)) = (builder_fragment, comma)
    else {
        return Err(expected.to_owned());
    };
    let (TokenTree::Punct(dollar2), TokenTree::Ident(opcode), TokenTree::Punct(colon2)) =
        (dollar2, opcode, colon2)
    else {
        return Err(expected.to_owned());
    };
    let TokenTree::Ident(opcode_fragment) = opcode_fragment else {
        return Err(expected.to_owned());
    };
    if dollar.as_char() != '$'
        || dollar2.as_char() != '$'
        || colon.as_char() != ':'
        || colon2.as_char() != ':'
        || comma.as_char() != ','
        || !ident_is(builder_fragment, "ident")
        || !ident_is(opcode_fragment, "ident")
    {
        return Err(expected.to_owned());
    }
    Ok((normalized_ident(builder), normalized_ident(opcode)))
}

const OPCODE_PLACEHOLDER: &str = "__macro_opcode_metavariable__";

fn substitute_macro_metavariable(
    tokens: &TokenStream,
    name: &str,
    replacement: &str,
) -> TokenStream {
    let mut substituted = TokenStream::new();
    let trees: Vec<TokenTree> = tokens.clone().into_iter().collect();
    let mut index = 0usize;
    while index < trees.len() {
        if token_is_punct(trees.get(index), '$')
            && matches!(trees.get(index + 1), Some(TokenTree::Ident(ident)) if ident_is(ident, name))
        {
            substituted.extend([TokenTree::Ident(proc_macro2::Ident::new(
                replacement,
                proc_macro2::Span::call_site(),
            ))]);
            index += 2;
            continue;
        }
        match &trees[index] {
            TokenTree::Group(group) => {
                let mut nested = proc_macro2::Group::new(
                    group.delimiter(),
                    substitute_macro_metavariable(&group.stream(), name, replacement),
                );
                nested.set_span(group.span());
                substituted.extend([TokenTree::Group(nested)]);
            }
            token => substituted.extend([token.clone()]),
        }
        index += 1;
    }
    substituted
}

fn macro_metavariables(tokens: &TokenStream) -> BTreeSet<String> {
    let trees: Vec<TokenTree> = tokens.clone().into_iter().collect();
    let mut names = BTreeSet::new();
    for index in 0..trees.len() {
        if token_is_punct(trees.get(index), '$')
            && let Some(TokenTree::Ident(ident)) = trees.get(index + 1)
        {
            names.insert(normalized_ident(ident));
        }
        if let TokenTree::Group(group) = &trees[index] {
            names.extend(macro_metavariables(&group.stream()));
        }
    }
    names
}

fn count_macro_metavariable(tokens: &TokenStream, name: &str) -> usize {
    let trees: Vec<TokenTree> = tokens.clone().into_iter().collect();
    let mut count = 0usize;
    for index in 0..trees.len() {
        if token_is_punct(trees.get(index), '$')
            && matches!(trees.get(index + 1), Some(TokenTree::Ident(ident)) if ident_is(ident, name))
        {
            count += 1;
        }
        if let TokenTree::Group(group) = &trees[index] {
            count += count_macro_metavariable(&group.stream(), name);
        }
    }
    count
}

#[cfg(test)]
mod path_tests;
