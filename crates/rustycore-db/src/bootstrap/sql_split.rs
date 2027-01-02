// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Pure SQL splitting, identifier escaping, and archive member selection for
//! offline `rustycore-db bootstrap` imports.

use std::collections::BTreeSet;
use std::path::PathBuf;

use anyhow::{Result, bail};
use wow_database::migration::DatabaseKind;

use super::PinnedBaselineArtifact;

/// Escape a MariaDB/MySQL identifier with backticks (`foo` -> `` `foo` ``,
/// doubling any embedded backticks) and reject empty or NUL-containing names.
pub(super) fn escape_mysql_ident(ident: &str) -> Result<String> {
    if ident.is_empty() || ident.contains('\0') {
        bail!("invalid MariaDB identifier {ident:?}");
    }
    Ok(format!("`{}`", ident.replace('`', "``")))
}

/// Match `candidate` against an ASCII case-insensitive `*`-wildcard `pattern`.
pub(super) fn wildcard_match_ascii_case_insensitive(pattern: &str, candidate: &str) -> bool {
    let pat = pattern.as_bytes();
    let text = candidate.as_bytes();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti = 0usize;

    while ti < text.len() {
        if pi < pat.len() && pat[pi].eq_ignore_ascii_case(&text[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < pat.len() && pat[pi] == b'*' {
            star_pi = Some(pi);
            pi += 1;
            star_ti = ti;
        } else if let Some(saved_pi) = star_pi {
            pi = saved_pi + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < pat.len() && pat[pi] == b'*' {
        pi += 1;
    }
    pi == pat.len()
}

/// Select the extracted `.sql` archive members belonging to `kind`.
///
/// - When `artifact.archive_members` declares explicit member filenames or
///   `*`-wildcard patterns for `kind`, every configured pattern must match at
///   least one extracted `.sql` basename; unmatched patterns fail closed.
/// - When `artifact.archive_members` has no entry for `kind` and the artifact
///   targets a single database, all extracted `.sql` files are returned
///   (preserving backward compatibility with single-DB archives).
/// - Multi-database archives without an explicit mapping for `kind` fail closed
///   so dumps can never cross-contaminate `world` and `hotfixes`.
pub(super) fn select_archive_sql_members_for_database(
    artifact: &PinnedBaselineArtifact,
    kind: DatabaseKind,
    extracted_sql_files: &[PathBuf],
) -> Result<Vec<PathBuf>> {
    if let Some(patterns) = artifact.archive_members.get(kind.as_str()) {
        if patterns.is_empty() {
            bail!(
                "baseline artifact {:?} declares an empty archive_members list for database {:?}",
                artifact.id,
                kind.as_str()
            );
        }
        let mut selected = Vec::new();
        let mut seen = BTreeSet::new();
        for pattern in patterns {
            let mut matched_any = false;
            for path in extracted_sql_files {
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if wildcard_match_ascii_case_insensitive(pattern, name) {
                    matched_any = true;
                    if seen.insert(path.clone()) {
                        selected.push(path.clone());
                    }
                }
            }
            if !matched_any {
                let available: Vec<String> = extracted_sql_files
                    .iter()
                    .filter_map(|p| p.file_name().and_then(|n| n.to_str()).map(str::to_owned))
                    .collect();
                bail!(
                    "baseline archive {} matched no SQL member for database {:?} with pattern {:?} (available: {:?})",
                    artifact.filename,
                    kind.as_str(),
                    pattern,
                    available
                );
            }
        }
        return Ok(selected);
    }

    if artifact.databases.len() == 1 {
        if extracted_sql_files.is_empty() {
            bail!(
                "baseline archive {} contained no .sql files for database {:?}",
                artifact.filename,
                kind.as_str()
            );
        }
        return Ok(extracted_sql_files.to_vec());
    }

    bail!(
        "multi-database baseline archive {} ({:?}) must declare [artifacts.archive_members] for database {:?}",
        artifact.filename,
        artifact.id,
        kind.as_str()
    )
}

/// If `rest` begins with a `DELIMITER <token>` directive at the start of a line,
/// returns `(new_delimiter, bytes_consumed_through_line_end)`.
fn parse_delimiter_directive(rest: &str) -> Option<(&str, usize)> {
    const KW: &str = "DELIMITER";
    if rest.len() <= KW.len() || !rest[..KW.len()].eq_ignore_ascii_case(KW) {
        return None;
    }
    let after_kw = &rest[KW.len()..];
    let first_ws = after_kw.as_bytes().first().copied()?;
    if !matches!(first_ws, b' ' | b'\t') {
        return None;
    }
    let line_end = rest.find('\n').map_or(rest.len(), |pos| pos + 1);
    let line_tail = rest[KW.len()..line_end].trim();
    let token = line_tail.split_ascii_whitespace().next()?;
    if token.is_empty() {
        return None;
    }
    Some((token, line_end))
}

fn line_comment_end(rest: &str) -> usize {
    rest.find('\n').unwrap_or(rest.len())
}

fn is_dash_line_comment(rest: &str) -> bool {
    let bytes = rest.as_bytes();
    if bytes.len() < 2 || bytes[0] != b'-' || bytes[1] != b'-' {
        return false;
    }
    match bytes.get(2).copied() {
        None => true,
        Some(next) => next.is_ascii_whitespace() || next == b'-',
    }
}

struct SqlSplitState<'a> {
    input: &'a str,
    statements: Vec<String>,
    current: String,
    delimiter: String,
    in_single: bool,
    in_double: bool,
    in_backtick: bool,
    in_exec_comment: bool,
    at_line_start: bool,
    pos: usize,
}

impl<'a> SqlSplitState<'a> {
    fn new(sql: &'a str) -> Self {
        Self {
            input: sql.strip_prefix('\u{feff}').unwrap_or(sql),
            statements: Vec::new(),
            current: String::new(),
            delimiter: ";".to_owned(),
            in_single: false,
            in_double: false,
            in_backtick: false,
            in_exec_comment: false,
            at_line_start: true,
            pos: 0,
        }
    }

    fn flush_current(&mut self) {
        let stmt = self.current.trim();
        if !stmt.is_empty() {
            self.statements.push(stmt.to_owned());
        }
        self.current.clear();
    }

    fn step_quoted_string(&mut self) {
        let quote = if self.in_single { '\'' } else { '"' };
        let Some(ch) = self.input[self.pos..].chars().next() else {
            return;
        };
        self.current.push(ch);
        self.pos += ch.len_utf8();
        if ch == '\\' {
            if let Some(escaped) = self.input[self.pos..].chars().next() {
                self.current.push(escaped);
                self.pos += escaped.len_utf8();
            }
        } else if ch == quote {
            if self.input[self.pos..].starts_with(quote) {
                self.current.push(quote);
                self.pos += 1;
            } else if self.in_single {
                self.in_single = false;
            } else {
                self.in_double = false;
            }
        }
        self.at_line_start = false;
    }

    fn step_backtick(&mut self) {
        let Some(ch) = self.input[self.pos..].chars().next() else {
            return;
        };
        self.current.push(ch);
        self.pos += ch.len_utf8();
        if ch == '`' {
            if self.input[self.pos..].starts_with('`') {
                self.current.push('`');
                self.pos += 1;
            } else {
                self.in_backtick = false;
            }
        }
        self.at_line_start = false;
    }

    fn step_exec_comment(&mut self) {
        let rest = &self.input[self.pos..];
        if rest.starts_with("*/") {
            self.current.push_str("*/");
            self.pos += 2;
            self.in_exec_comment = false;
            self.at_line_start = false;
            return;
        }
        let Some(ch) = rest.chars().next() else {
            return;
        };
        match ch {
            '\'' => self.in_single = true,
            '"' => self.in_double = true,
            '`' => self.in_backtick = true,
            _ => {}
        }
        self.current.push(ch);
        self.pos += ch.len_utf8();
        self.at_line_start = ch == '\n';
    }

    fn step_normal(&mut self) {
        let rest = &self.input[self.pos..];
        if self.at_line_start
            && let Some((new_delim, consumed)) = parse_delimiter_directive(rest)
        {
            self.flush_current();
            self.delimiter.clear();
            self.delimiter.push_str(new_delim);
            self.pos += consumed;
            self.at_line_start = true;
            return;
        }

        if rest.starts_with("/*!") {
            self.current.push_str("/*!");
            self.pos += 3;
            self.in_exec_comment = true;
            self.at_line_start = false;
            return;
        }

        if rest.starts_with("/*") {
            let after_open = &self.input[self.pos + 2..];
            if let Some(close_rel) = after_open.find("*/") {
                self.pos += 2 + close_rel + 2;
            } else {
                self.pos = self.input.len();
            }
            if !self.current.is_empty() && !self.current.ends_with(char::is_whitespace) {
                self.current.push(' ');
            }
            return;
        }

        if rest.starts_with('#') || is_dash_line_comment(rest) {
            self.pos += line_comment_end(rest);
            return;
        }

        if !self.delimiter.is_empty() && rest.starts_with(self.delimiter.as_str()) {
            self.flush_current();
            self.pos += self.delimiter.len();
            self.at_line_start = false;
            return;
        }

        let Some(ch) = rest.chars().next() else {
            return;
        };
        match ch {
            '\'' => {
                self.in_single = true;
                self.at_line_start = false;
            }
            '"' => {
                self.in_double = true;
                self.at_line_start = false;
            }
            '`' => {
                self.in_backtick = true;
                self.at_line_start = false;
            }
            '\n' => self.at_line_start = true,
            ' ' | '\t' | '\r' => {}
            _ => self.at_line_start = false,
        }
        self.current.push(ch);
        self.pos += ch.len_utf8();
    }

    fn finish(mut self) -> Vec<String> {
        while self.pos < self.input.len() {
            if self.in_single || self.in_double {
                self.step_quoted_string();
            } else if self.in_backtick {
                self.step_backtick();
            } else if self.in_exec_comment {
                self.step_exec_comment();
            } else {
                self.step_normal();
            }
        }
        self.flush_current();
        self.statements
    }
}

/// Split a mysqldump / MariaDB SQL script into executable statements.
///
/// Handles:
/// - Single-quoted (`'...'`) and double-quoted (`"..."`) strings with `\` escapes
///   and doubled quote escapes (`''`, `""`)
/// - Backtick-quoted identifiers (`` `...` ``) with doubled backtick escapes (`` `` ``)
/// - `--` and `#` line comments (stripped)
/// - Regular `/* ... */` block comments (stripped without splitting on `;` inside)
/// - MySQL conditional executable comments `/*! ... */` (preserved verbatim for MariaDB)
/// - Client `DELIMITER <tok>` directives (switches active statement delimiter without
///   emitting `DELIMITER` as server SQL)
pub(super) fn split_bootstrap_sql(sql: &str) -> Vec<String> {
    SqlSplitState::new(sql).finish()
}
