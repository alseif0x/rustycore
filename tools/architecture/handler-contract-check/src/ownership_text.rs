// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Text and cfg-predicate helpers for `#[path]` module splicing and ownership classification.

use std::path::Path;

use quote::ToTokens;
use syn::Attribute;
use syn::spanned::Spanned;

/// Whether a normalized cfg makes its item test-only.
///
/// Not a string comparison: `cfg(all(test))` and `cfg(all(test, unix))` are
/// test-only too, and reading them as production-capable charges an entire
/// test child against a production ceiling. `any(..)` is not, since one of its
/// branches can hold without `test`, and a negation is not.
pub(crate) fn cfg_is_test_only(cfg: &str) -> bool {
    let compact = cfg.replace(' ', "");
    let Some(inner) = compact
        .strip_prefix("cfg(")
        .and_then(|rest| rest.strip_suffix(')'))
    else {
        return false;
    };
    cfg_predicate_is_test_only(inner)
}

fn cfg_predicate_is_test_only(predicate: &str) -> bool {
    if predicate == "test" || predicate == "feature=\"test-fixtures\"" {
        return true;
    }
    if let Some(inner) = predicate
        .strip_prefix("all(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        // `all(..)` holds only if every term does, so one test-only term makes
        // the whole thing test-only.
        return split_top_level_predicates(inner)
            .iter()
            .any(|term| cfg_predicate_is_test_only(term));
    }
    if let Some(inner) = predicate
        .strip_prefix("any(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        // `any(..)` holds if any term does, so it is test-only only when every
        // term is.
        let terms = split_top_level_predicates(inner);
        return !terms.is_empty() && terms.iter().all(|term| cfg_predicate_is_test_only(term));
    }
    if let Some(inner) = predicate
        .strip_prefix("not(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        // Double negation is the only shape that survives: `not(not(test))` is
        // `test`. A single `not(test)` is the opposite of test-only.
        return inner
            .strip_prefix("not(")
            .and_then(|rest| rest.strip_suffix(')'))
            .is_some_and(cfg_predicate_is_test_only);
    }
    // Anything else -- a bare feature, a target predicate -- is not test-only.
    false
}

fn split_top_level_predicates(inner: &str) -> Vec<&str> {
    let mut terms = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (index, character) in inner.char_indices() {
        match character {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                terms.push(&inner[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    terms.push(&inner[start..]);
    terms
}

/// Skip leading whitespace and comments, so an attribute written with trivia
/// between its tokens is still recognised as one.
fn strip_rust_trivia_prefix(text: &str) -> &str {
    let mut rest = text.trim_start();
    loop {
        if let Some(after) = rest.strip_prefix("/*") {
            let mut depth = 1usize;
            let mut cursor = after;
            while depth > 0 {
                if let Some(next) = cursor.strip_prefix("/*") {
                    depth += 1;
                    cursor = next;
                } else if let Some(next) = cursor.strip_prefix("*/") {
                    depth -= 1;
                    cursor = next;
                } else {
                    match cursor.chars().next() {
                        Some(character) => cursor = &cursor[character.len_utf8()..],
                        None => return "",
                    }
                }
            }
            rest = cursor.trim_start();
        } else if let Some(after) = rest.strip_prefix("//") {
            rest = after.find('\n').map_or("", |end| after[end..].trim_start());
        } else {
            return rest;
        }
    }
}

/// Drop a leading `#!` shebang line.
///
/// Only a first line starting `#!` and not `#![`, which is the shebang rather
/// than an inner attribute.
pub(crate) fn strip_shebang(source: &str) -> String {
    let Some(rest) = source.strip_prefix("#!") else {
        return source.to_owned();
    };
    if strip_rust_trivia_prefix(rest).starts_with('[') {
        return source.to_owned();
    }
    match source.find('\n') {
        // The newline is kept so byte offsets after it do not shift.
        Some(end) => source[end..].to_owned(),
        None => String::new(),
    }
}

/// Drop a `#![cfg(test)]` that the `mod` declaration already states.
pub(crate) fn strip_inner_cfg_test(
    child: &str,
    module_attributes: &[Attribute],
    child_path: &Path,
) -> Result<String, String> {
    let module_is_test_only = module_attributes.iter().any(|attribute| {
        attribute.path().is_ident("cfg")
            && attribute.to_token_stream().to_string().replace(' ', "") == "#[cfg(test)]"
    });
    if !module_is_test_only || !child.contains("#!") {
        return Ok(child.to_owned());
    }
    let syntax = syn::parse_file(child)
        .map_err(|error| format!("cannot parse {}: {error}", child_path.display()))?;
    if syntax.attrs.is_empty() {
        return Ok(child.to_owned());
    }
    let mut body = child.to_owned();
    let mut ranges = Vec::new();
    for attribute in &syntax.attrs {
        let text = attribute.to_token_stream().to_string().replace(' ', "");
        if text == "#![cfg(test)]" {
            ranges.push(attribute.span().byte_range());
        }
    }
    ranges.sort_by_key(|range| range.start);
    for range in ranges.into_iter().rev() {
        body.replace_range(range, "");
    }
    Ok(body)
}
