// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ `ChatHandler::ParseCommands` & `ChatCommandNode` tokenizer/resolver
//! (`Chat.cpp:177-198`, `ChatCommand.cpp`).

/// C++ `ChatHandler::ParseCommands` (`Chat.cpp:177-198`):
/// returns the command body without its leading `.` or `!` prefix when `text`
/// is a valid GM command invocation, or `None` for normal chat (`"..."`,
/// `"!!"`, `"."`, `". foo"`, `"hello"`).
pub fn strip_gm_command_prefix_like_cpp(text: &str) -> Option<&str> {
    let (prefix, rest) = if let Some(rest) = text.strip_prefix('.') {
        ('.', rest)
    } else if let Some(rest) = text.strip_prefix('!') {
        ('!', rest)
    } else {
        return None;
    };
    let second = rest.chars().next()?;
    // Ignore repeated prefix (`..`, `!!`) or whitespace immediately after prefix (`. `).
    if second == prefix || second == ' ' || second == '\t' {
        return None;
    }
    Some(rest)
}

/// Fast predicate used by chat ingress handlers to decide whether to route text
/// through the GM command dispatcher before chat validation/alive checks.
pub fn is_gm_command_candidate_like_cpp(text: &str) -> bool {
    strip_gm_command_prefix_like_cpp(text).is_some()
}

/// Split the first whitespace-delimited command token from the remaining raw
/// argument tail.
pub fn split_first_token_like_cpp(input: &str) -> Option<(&str, &str)> {
    let trimmed = input.trim_start();
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.split_once(char::is_whitespace) {
        Some((token, rest)) => Some((token, rest.trim_start())),
        None => Some((trimmed, "")),
    }
}

/// Tokenize command arguments, preserving quoted strings (`"Silvermoon City"`)
/// and WoW client hyperlinks (`|cff71d5ff|Hspell:133|h[Fireball]|h|r`) as
/// single tokens even when display names contain spaces.
pub fn tokenize_gm_args_like_cpp(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        if chars[i] == '"' {
            i += 1;
            let mut token = String::new();
            while i < chars.len() && chars[i] != '"' {
                token.push(chars[i]);
                i += 1;
            }
            if i < chars.len() && chars[i] == '"' {
                i += 1;
            }
            tokens.push(token);
            continue;
        }
        // Keep full WoW hyperlink (`|c...|H...|h[...]|h|r` or `|H...|h[...]|h`) intact.
        if chars[i] == '|' && i + 1 < chars.len() && matches!(chars[i + 1], 'c' | 'C' | 'H') {
            let start = i;
            let mut saw_close_bracket = false;
            while i < chars.len() {
                if saw_close_bracket
                    && chars[i] == '|'
                    && i + 1 < chars.len()
                    && chars[i + 1] == 'h'
                {
                    // Closing `|h` after `]`, plus optional trailing `|r`.
                    i += 2;
                    if i + 1 < chars.len() && chars[i] == '|' && chars[i + 1] == 'r' {
                        i += 2;
                    }
                    break;
                }
                if chars[i] == ']' {
                    saw_close_bracket = true;
                }
                i += 1;
            }
            tokens.push(chars[start..i].iter().collect());
            continue;
        }
        let start = i;
        while i < chars.len() && !chars[i].is_whitespace() {
            i += 1;
        }
        tokens.push(chars[start..i].iter().collect());
    }
    tokens
}

/// Extract a numeric ID from either a plain integer token (`"133"`) or a WoW
/// shift-click hyperlink (`"|cff71d5ff|Hspell:133|h[Fireball]|h|r"`,
/// `"|Hitem:6948:0:0|h[Hearthstone]|h"`, `"|Hquest:783:1|h[A Threat Within]|h"`).
pub fn parse_id_or_hyperlink_like_cpp(token: &str, expected_link_kind: &str) -> Option<u32> {
    let trimmed = token.trim();
    if let Ok(direct) = trimmed.parse::<u32>() {
        return Some(direct);
    }
    let marker = format!("|H{expected_link_kind}:");
    let (_, rest) = trimmed.split_once(&marker)?;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<u32>().ok()
}

/// Metadata descriptor for one registered GM command leaf or group path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GmCommandDescriptorLikeCpp<Id: Copy> {
    /// Space-separated canonical command path (e.g. `"modify money"`, `"tele"`).
    pub path: &'static str,
    /// Required RBAC permission ID (`wow_data::RBAC_PERM_COMMAND_*`).
    pub permission: u32,
    /// Brief usage / help line shown by `.help` and `.commands`.
    pub help: &'static str,
    /// Caller-defined handler identifier.
    pub id: Id,
}

/// Result of resolving a GM command line against a command table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GmCommandResolutionLikeCpp<Id: Copy> {
    Matched {
        descriptor: GmCommandDescriptorLikeCpp<Id>,
        args: String,
    },
    Ambiguous {
        token: String,
        candidates: Vec<&'static str>,
    },
    NotFound,
}

/// Resolve a command line (already stripped of `.` / `!`) against `commands`,
/// matching C++ `ChatCommandNode` hierarchical case-insensitive prefix rules:
///
/// 1. Only commands for which `has_permission(cmd.permission)` is true are
///    visible to the resolver (unauthorized commands behave identically to
///    non-existent commands for stealth parity).
/// 2. At each word depth, an exact case-insensitive match wins over prefix
///    matches; a unique prefix match advances; multiple prefix matches return
///    `Ambiguous`.
/// 3. If a parent command matches and the next token does NOT match any child
///    subcommand, the parent command is executed with the remaining text as args
///    (e.g. `.gm on` -> `gm` with args `"on"`, while `.gm fly on` -> `gm fly`
///    with args `"on"`).
pub fn resolve_gm_command_like_cpp<Id: Copy>(
    command_line: &str,
    commands: &[GmCommandDescriptorLikeCpp<Id>],
    has_permission: impl Fn(u32) -> bool,
) -> GmCommandResolutionLikeCpp<Id> {
    let authorized: Vec<(&GmCommandDescriptorLikeCpp<Id>, Vec<&str>)> = commands
        .iter()
        .filter(|cmd| has_permission(cmd.permission))
        .map(|cmd| (cmd, cmd.path.split_whitespace().collect()))
        .collect();

    let mut depth = 0_usize;
    let mut remaining = command_line.trim_start();
    let mut active = authorized;
    let mut best_leaf: Option<(GmCommandDescriptorLikeCpp<Id>, &str)> = None;

    loop {
        let Some((token, next_remaining)) = split_first_token_like_cpp(remaining) else {
            break;
        };
        let token_lower = token.to_ascii_lowercase();

        // Collect unique child keywords at `depth`.
        let mut exact_kw: Option<&str> = None;
        let mut prefix_kws: Vec<&str> = Vec::new();
        for (_, parts) in &active {
            if let Some(&kw) = parts.get(depth) {
                let kw_lower = kw.to_ascii_lowercase();
                if kw_lower == token_lower {
                    exact_kw = Some(kw);
                } else if kw_lower.starts_with(&token_lower) && !prefix_kws.contains(&kw) {
                    prefix_kws.push(kw);
                }
            }
        }

        let matched_kw = if let Some(exact) = exact_kw {
            exact
        } else if prefix_kws.len() == 1 {
            prefix_kws[0]
        } else if prefix_kws.len() > 1 {
            prefix_kws.sort_unstable();
            return GmCommandResolutionLikeCpp::Ambiguous {
                token: token.to_string(),
                candidates: prefix_kws,
            };
        } else {
            // No subcommand matches `token`; fall back to already-matched parent if any.
            break;
        };

        active.retain(|(_, parts)| {
            parts
                .get(depth)
                .is_some_and(|kw| kw.eq_ignore_ascii_case(matched_kw))
        });

        // Record exact leaf at this depth (if one exists) before attempting to descend deeper.
        if let Some((desc, _)) = active.iter().find(|(_, parts)| parts.len() == depth + 1) {
            best_leaf = Some((**desc, next_remaining));
        }

        depth += 1;
        remaining = next_remaining;

        // If no deeper subcommands exist under this branch, stop descending.
        if !active.iter().any(|(_, parts)| parts.len() > depth) {
            break;
        }
    }

    if let Some((descriptor, args)) = best_leaf {
        return GmCommandResolutionLikeCpp::Matched {
            descriptor,
            args: args.to_string(),
        };
    }

    GmCommandResolutionLikeCpp::NotFound
}

/// Escape raw `|` characters in system feedback strings (`ChatHandler::SendSysMessage`,
/// `Chat.cpp:120-127`), preserving lines split by `\n`.
pub fn escape_sys_message_lines_like_cpp(text: &str) -> Vec<String> {
    text.split('\n')
        .map(|line| line.replace('|', "||"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_TABLE: &[GmCommandDescriptorLikeCpp<&'static str>] = &[
        GmCommandDescriptorLikeCpp {
            path: "gm",
            permission: 371,
            help: "Toggle GM mode",
            id: "gm",
        },
        GmCommandDescriptorLikeCpp {
            path: "gm fly",
            permission: 373,
            help: "Toggle GM fly",
            id: "gm_fly",
        },
        GmCommandDescriptorLikeCpp {
            path: "gm visible",
            permission: 376,
            help: "Toggle GM visibility",
            id: "gm_visible",
        },
        GmCommandDescriptorLikeCpp {
            path: "modify money",
            permission: 554,
            help: "Modify money",
            id: "mod_money",
        },
        GmCommandDescriptorLikeCpp {
            path: "modify mana",
            permission: 553,
            help: "Modify mana",
            id: "mod_mana",
        },
        GmCommandDescriptorLikeCpp {
            path: "tele",
            permission: 737,
            help: "Teleport to named location",
            id: "tele",
        },
    ];

    #[test]
    fn command_prefix_rules_match_cpp() {
        assert_eq!(strip_gm_command_prefix_like_cpp(".gps"), Some("gps"));
        assert_eq!(
            strip_gm_command_prefix_like_cpp("!tele dalaran"),
            Some("tele dalaran")
        );
        assert_eq!(strip_gm_command_prefix_like_cpp("."), None);
        assert_eq!(strip_gm_command_prefix_like_cpp("..."), None);
        assert_eq!(strip_gm_command_prefix_like_cpp("!!"), None);
        assert_eq!(strip_gm_command_prefix_like_cpp(". spaced"), None);
        assert_eq!(strip_gm_command_prefix_like_cpp("hello"), None);
    }

    #[test]
    fn tokenizer_and_hyperlink_parser_handle_quotes_and_links() {
        let tokens = tokenize_gm_args_like_cpp(
            r#""Silvermoon City" |cff71d5ff|Hspell:133|h[Fireball Rank 1]|h|r 42"#,
        );
        assert_eq!(
            tokens,
            vec![
                "Silvermoon City",
                "|cff71d5ff|Hspell:133|h[Fireball Rank 1]|h|r",
                "42",
            ]
        );
        assert_eq!(
            parse_id_or_hyperlink_like_cpp(&tokens[1], "spell"),
            Some(133)
        );
        assert_eq!(parse_id_or_hyperlink_like_cpp(&tokens[1], "item"), None);
        assert_eq!(parse_id_or_hyperlink_like_cpp("6948", "item"), Some(6948));
        assert_eq!(
            parse_id_or_hyperlink_like_cpp("|cffffffff|Hitem:6948:0:0|h[Hearthstone]|h|r", "item"),
            Some(6948)
        );
    }

    #[test]
    fn hierarchical_prefix_resolution_and_rbac_filtering_match_cpp() {
        // Parent with non-subcommand arg falls back to `.gm` with args "on".
        let res = resolve_gm_command_like_cpp("gm on", TEST_TABLE, |_| true);
        assert_eq!(
            res,
            GmCommandResolutionLikeCpp::Matched {
                descriptor: TEST_TABLE[0],
                args: "on".to_string(),
            }
        );

        // Unique prefix descends to `.gm fly` with args "on".
        let res = resolve_gm_command_like_cpp("gm f on", TEST_TABLE, |_| true);
        assert_eq!(
            res,
            GmCommandResolutionLikeCpp::Matched {
                descriptor: TEST_TABLE[1],
                args: "on".to_string(),
            }
        );

        // Ambiguous prefix `modify m` reports both `mana` and `money`.
        let res = resolve_gm_command_like_cpp("mod m 100", TEST_TABLE, |_| true);
        assert_eq!(
            res,
            GmCommandResolutionLikeCpp::Ambiguous {
                token: "m".to_string(),
                candidates: vec!["mana", "money"],
            }
        );

        // When only `modify money` is permitted, `mod m` resolves unambiguously!
        let res = resolve_gm_command_like_cpp("mod m 100", TEST_TABLE, |perm| perm == 554);
        assert_eq!(
            res,
            GmCommandResolutionLikeCpp::Matched {
                descriptor: TEST_TABLE[3],
                args: "100".to_string(),
            }
        );

        // Unauthorized command returns NotFound for stealth passthrough.
        let res = resolve_gm_command_like_cpp("tele dalaran", TEST_TABLE, |_| false);
        assert_eq!(res, GmCommandResolutionLikeCpp::NotFound);
    }

    #[test]
    fn command_parser_handles_multibyte_utf8_and_malformed_hyperlinks_safely() {
        assert_eq!(strip_gm_command_prefix_like_cpp(".привет"), Some("привет"));
        assert_eq!(strip_gm_command_prefix_like_cpp("!ñ"), Some("ñ"));
        assert_eq!(strip_gm_command_prefix_like_cpp(".😀"), Some("😀"));
        assert_eq!(strip_gm_command_prefix_like_cpp(". привет"), None);
        assert_eq!(strip_gm_command_prefix_like_cpp("привет"), None);

        assert_eq!(
            split_first_token_like_cpp("привет\u{00A0}мир"),
            Some(("привет", "мир"))
        );
        assert_eq!(
            split_first_token_like_cpp("español   texto"),
            Some(("español", "texto"))
        );
        assert_eq!(split_first_token_like_cpp("😀"), Some(("😀", "")));

        let tokens = tokenize_gm_args_like_cpp(
            r#""Ciudad de Lunargenta" |cff71d5ff|Hspell:133|h[Огненный шар]|h|r |c1234567é"#,
        );
        assert_eq!(
            tokens,
            vec![
                "Ciudad de Lunargenta",
                "|cff71d5ff|Hspell:133|h[Огненный шар]|h|r",
                "|c1234567é",
            ]
        );
        assert_eq!(
            parse_id_or_hyperlink_like_cpp(&tokens[1], "spell"),
            Some(133)
        );
        assert_eq!(parse_id_or_hyperlink_like_cpp(&tokens[2], "spell"), None);
        assert_eq!(parse_id_or_hyperlink_like_cpp("|Hspell:é", "spell"), None);
        assert_eq!(
            parse_id_or_hyperlink_like_cpp("|Hitem:49623:0|h[Agonía de Sombras]|h", "item"),
            Some(49623)
        );

        // Repeated unclosed `|h` markers must terminate cleanly without panicking.
        let malformed_tokens = tokenize_gm_args_like_cpp("|c|h|h|h|h |Hitem:1|h[é");
        assert_eq!(malformed_tokens, vec!["|c|h|h|h|h |Hitem:1|h[é"]);
    }
}
