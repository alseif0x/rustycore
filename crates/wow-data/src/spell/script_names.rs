// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Immutable `world.spell_script_names` catalog (`ObjectMgr::LoadSpellScriptNames`,
//! `ObjectMgr.cpp:6009-6076`).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// One raw row read from `world.spell_script_names`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpellScriptNameRowLikeCpp {
    pub spell_id: i32,
    pub script_name: String,
}

/// Startup validation and expansion counters for [`SpellScriptNamesStoreLikeCpp`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpellScriptNamesLoadReportLikeCpp {
    pub loaded_row_count: usize,
    pub expanded_binding_count: usize,
    pub skipped_missing_spell: usize,
    pub skipped_empty_name: usize,
    pub skipped_duplicate: usize,
}

/// Immutable spell -> ordered, deduplicated C++ `ScriptName` multimap
/// (`ObjectMgr::_spellScriptsStore`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpellScriptNamesStoreLikeCpp {
    by_spell_id: HashMap<u32, Box<[Arc<str>]>>,
}

fn intern_script_name(interned: &mut HashSet<Arc<str>>, name: &str) -> Arc<str> {
    if let Some(existing) = interned.get(name) {
        Arc::clone(existing)
    } else {
        let arc: Arc<str> = Arc::from(name);
        interned.insert(Arc::clone(&arc));
        arc
    }
}

fn insert_binding(
    builders: &mut HashMap<u32, Vec<Arc<str>>>,
    spell_id: u32,
    name: Arc<str>,
) -> bool {
    let entry = builders.entry(spell_id).or_default();
    if entry
        .iter()
        .any(|existing| existing.as_ref() == name.as_ref())
    {
        false
    } else {
        entry.push(name);
        true
    }
}

fn finalize_store(builders: HashMap<u32, Vec<Arc<str>>>) -> SpellScriptNamesStoreLikeCpp {
    SpellScriptNamesStoreLikeCpp {
        by_spell_id: builders
            .into_iter()
            .map(|(spell_id, names)| (spell_id, names.into_boxed_slice()))
            .collect(),
    }
}

impl SpellScriptNamesStoreLikeCpp {
    /// Validate, deduplicate, and expand negative all-ranks `-spell_id` rows
    /// like C++ `ObjectMgr::LoadSpellScriptNames` (`ObjectMgr.cpp:6009-6076`).
    pub fn from_rows_and_stores_like_cpp(
        rows: impl IntoIterator<Item = SpellScriptNameRowLikeCpp>,
        spell_exists: impl Fn(u32) -> bool,
        chains: Option<&crate::SpellChainStoreLikeCpp>,
    ) -> (Self, SpellScriptNamesLoadReportLikeCpp) {
        let mut builders: HashMap<u32, Vec<Arc<str>>> = HashMap::new();
        let mut interned: HashSet<Arc<str>> = HashSet::new();
        let mut report = SpellScriptNamesLoadReportLikeCpp::default();

        for row in rows {
            let trimmed = row.script_name.trim();
            if trimmed.is_empty() {
                report.skipped_empty_name += 1;
                continue;
            }
            let root_id = row.spell_id.unsigned_abs();
            if row.spell_id == 0 || !spell_exists(root_id) {
                report.skipped_missing_spell += 1;
                continue;
            }

            let mut target_spell_ids = Vec::new();
            if row.spell_id > 0 {
                target_spell_ids.push(root_id);
            } else if let Some(chains) = chains
                && let Some(node) = chains.spell_chain_node_like_cpp(root_id)
            {
                if node.first_spell_id != root_id {
                    continue;
                }
                let mut current = root_id;
                let mut visited = Vec::new();
                while current != 0 && !visited.contains(&current) {
                    visited.push(current);
                    if spell_exists(current) {
                        target_spell_ids.push(current);
                    }
                    current = chains.next_spell_in_chain_like_cpp(current);
                }
            } else {
                target_spell_ids.push(root_id);
            }

            let name = intern_script_name(&mut interned, trimmed);
            let mut added_any = false;
            for spell_id in target_spell_ids {
                if insert_binding(&mut builders, spell_id, Arc::clone(&name)) {
                    report.expanded_binding_count += 1;
                    added_any = true;
                } else {
                    report.skipped_duplicate += 1;
                }
            }
            if added_any {
                report.loaded_row_count += 1;
            }
        }

        (finalize_store(builders), report)
    }

    /// Construct directly from exact `(spell_id, script_name)` pairs for unit tests.
    pub fn from_exact_pairs_like_cpp(pairs: impl IntoIterator<Item = (u32, &'static str)>) -> Self {
        let mut builders: HashMap<u32, Vec<Arc<str>>> = HashMap::new();
        let mut interned: HashSet<Arc<str>> = HashSet::new();
        for (spell_id, script_name) in pairs {
            let trimmed = script_name.trim();
            if spell_id == 0 || trimmed.is_empty() {
                continue;
            }
            let name = intern_script_name(&mut interned, trimmed);
            let _ = insert_binding(&mut builders, spell_id, name);
        }
        finalize_store(builders)
    }

    pub fn script_names_for_spell_like_cpp(&self, spell_id: u32) -> &[Arc<str>] {
        self.by_spell_id.get(&spell_id).map_or(&[], Box::as_ref)
    }

    pub fn has_spell_scripts_like_cpp(&self, spell_id: u32) -> bool {
        !self.script_names_for_spell_like_cpp(spell_id).is_empty()
    }

    pub fn len_spells_like_cpp(&self) -> usize {
        self.by_spell_id.len()
    }

    pub fn total_bindings_like_cpp(&self) -> usize {
        self.by_spell_id.values().map(|names| names.len()).sum()
    }

    pub fn iter_all_script_names_like_cpp(&self) -> impl Iterator<Item = &str> {
        self.by_spell_id
            .values()
            .flat_map(|names| names.iter().map(|name| -> &str { name }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SpellChainStoreLikeCpp, SpellRankEdgeLikeCpp};

    fn row(spell_id: i32, script_name: &str) -> SpellScriptNameRowLikeCpp {
        SpellScriptNameRowLikeCpp {
            spell_id,
            script_name: script_name.to_string(),
        }
    }

    fn edge(spell_id: u32, supercedes_spell_id: u32) -> SpellRankEdgeLikeCpp {
        SpellRankEdgeLikeCpp {
            spell_id,
            supercedes_spell_id,
        }
    }

    fn names_of(store: &SpellScriptNamesStoreLikeCpp, spell_id: u32) -> Vec<&str> {
        store
            .script_names_for_spell_like_cpp(spell_id)
            .iter()
            .map(AsRef::as_ref)
            .collect()
    }

    #[test]
    fn preserves_order_deduplicates_interns_and_skips_invalid_rows() {
        let (store, report) = SpellScriptNamesStoreLikeCpp::from_rows_and_stores_like_cpp(
            [
                row(100, "  spell_alpha  "),
                row(100, "spell_beta"),
                row(100, "spell_alpha"),
                row(200, "spell_alpha"),
                row(300, "   "),
                row(0, "spell_zero"),
                row(999, "spell_missing"),
            ],
            |id| matches!(id, 100 | 200 | 300),
            None,
        );
        assert_eq!(
            report,
            SpellScriptNamesLoadReportLikeCpp {
                loaded_row_count: 3,
                expanded_binding_count: 3,
                skipped_missing_spell: 2,
                skipped_empty_name: 1,
                skipped_duplicate: 1,
            }
        );
        assert_eq!(store.len_spells_like_cpp(), 2);
        assert_eq!(store.total_bindings_like_cpp(), 3);
        assert_eq!(names_of(&store, 100), vec!["spell_alpha", "spell_beta"]);
        assert_eq!(names_of(&store, 200), vec!["spell_alpha"]);
        assert!(Arc::ptr_eq(
            &store.script_names_for_spell_like_cpp(100)[0],
            &store.script_names_for_spell_like_cpp(200)[0],
        ));
        assert!(store.has_spell_scripts_like_cpp(100) && !store.has_spell_scripts_like_cpp(300));
    }

    #[test]
    fn negative_spell_id_expands_all_ranks_and_falls_back_when_unranked() {
        let chains = SpellChainStoreLikeCpp::from_skill_line_ability_supercedes_like_cpp(
            [edge(101, 100), edge(102, 101)],
            |id| matches!(id, 100..=102),
        );
        let (store, report) = SpellScriptNamesStoreLikeCpp::from_rows_and_stores_like_cpp(
            [
                row(101, "spell_ranked"),
                row(-100, "spell_ranked"),
                row(-101, "spell_non_first_rank"),
                row(-500, "spell_unranked"),
                row(-999, "spell_missing_root"),
            ],
            |id| matches!(id, 100..=102 | 500),
            Some(&chains),
        );
        assert_eq!(
            report,
            SpellScriptNamesLoadReportLikeCpp {
                loaded_row_count: 3,
                expanded_binding_count: 4,
                skipped_missing_spell: 1,
                skipped_empty_name: 0,
                skipped_duplicate: 1,
            }
        );
        for id in [100, 101, 102] {
            assert_eq!(names_of(&store, id), vec!["spell_ranked"]);
        }
        assert!(Arc::ptr_eq(
            &store.script_names_for_spell_like_cpp(100)[0],
            &store.script_names_for_spell_like_cpp(102)[0],
        ));
        assert_eq!(names_of(&store, 500), vec!["spell_unranked"]);
    }

    #[test]
    fn exact_pairs_helper_and_iter_all_work_deterministically() {
        let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
            (10, "spell_one"),
            (10, "spell_two"),
            (10, "spell_one"),
            (20, "spell_one"),
            (0, "spell_ignored"),
            (30, "   "),
        ]);
        assert_eq!(store.len_spells_like_cpp(), 2);
        assert_eq!(store.total_bindings_like_cpp(), 3);
        let mut all: Vec<&str> = store.iter_all_script_names_like_cpp().collect();
        all.sort_unstable();
        assert_eq!(all, vec!["spell_one", "spell_one", "spell_two"]);
    }
}
