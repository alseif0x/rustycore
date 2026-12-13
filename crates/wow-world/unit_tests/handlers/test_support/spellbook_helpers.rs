// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![cfg(test)]

use super::session_helpers::rep_spell_trait_def_ids;
use crate::handlers::test_support::session_shim_helpers_12 as s12;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use wow_data::TalentTabStore;
use wow_world_spell::canonical_player_spell_record_like_cpp;

use crate::session::{
    RepresentedPlayerSkillLikeCpp, RepresentedPlayerSpellLikeCpp,
    RepresentedPlayerSpellStateLikeCpp, WorldSession,
};

pub(crate) fn is_spell_learn_spell(session: &WorldSession, spell_id: u32) -> bool {
    session
        .catalogs
        .spell_catalogs
        .spell_learn_spell_store
        .as_ref()
        .is_some_and(|store| store.is_spell_learn_spell_like_cpp(spell_id))
}

pub(crate) fn is_spell_learn_to_spell(
    session: &WorldSession,
    spell_id1: u32,
    spell_id2: u32,
) -> bool {
    session
        .catalogs
        .spell_catalogs
        .spell_learn_spell_store
        .as_ref()
        .is_some_and(|store| store.is_spell_learn_to_spell_like_cpp(spell_id1, spell_id2))
}

pub(crate) fn favorite_known_spells(session: &WorldSession) -> HashSet<i32> {
    wow_world_spell::with_player_spell_runtime_like_cpp(session, |runtime| {
        runtime
            .favorite_known_spells_like_cpp()
            .iter()
            .copied()
            .collect()
    })
    .unwrap_or_default()
}

pub(crate) fn fixture_set_known_spells(session: &mut WorldSession, spells: Vec<i32>) {
    session
        .core
        .invalidate_canonical_player_spell_hit_aura_authority_like_cpp();
    wow_world_spell::invalidate_represented_player_spell_rows_like_cpp(session);
    let _ = session.mutate_player_spell_runtime_like_cpp(|runtime| {
        runtime.replace_known_spells_and_prune_derived_like_cpp(spells);
    });
    wow_world_spell::learn_account_mount_spells_like_cpp(session);
}

pub(crate) fn fixture_learn_spell(session: &mut WorldSession, spell_id: i32) {
    if !known_spells(session).contains(&spell_id) {
        session
            .core
            .invalidate_canonical_player_spell_hit_aura_authority_like_cpp();
    }
    wow_world_spell::invalidate_represented_player_spell_rows_like_cpp(session);
    let _ = session.mutate_player_spell_runtime_like_cpp(|runtime| {
        runtime.learn_known_spell_id_unless_known_like_cpp(spell_id);
    });
}

pub(crate) fn fixture_learn_dep_spell(session: &mut WorldSession, spell_id: i32) {
    fixture_learn_spell(session, spell_id);
    let _ = session.mutate_player_spell_runtime_like_cpp(|runtime| {
        runtime.mark_dependent_learned_spell_like_cpp(spell_id);
    });
}

pub(crate) fn mutate_spell_runtime<R>(
    session: &mut WorldSession,
    apply: impl FnOnce(&mut wow_entities::PlayerSpellRuntimeState) -> R,
) -> Option<R> {
    session.mutate_player_spell_runtime_like_cpp(apply)
}

pub(crate) fn set_spell_trait_def_id(
    session: &mut WorldSession,
    spell_id: i32,
    trait_definition_id: i32,
) {
    if known_spells(session).contains(&spell_id) && trait_definition_id > 0 {
        if rep_spell_trait_def_ids(session).get(&spell_id).copied() != Some(trait_definition_id) {
            session
                .core
                .invalidate_canonical_player_spell_hit_aura_authority_like_cpp();
        }
        let _ = session.mutate_player_spell_runtime_like_cpp(|runtime| {
            runtime.set_trait_definition_id_like_cpp(spell_id, Some(trait_definition_id));
        });
    }
}

pub(crate) fn fixture_set_complete_spell_traits(
    session: &mut WorldSession,
    traits: impl IntoIterator<Item = (i32, i32)>,
) -> bool {
    session
        .core
        .invalidate_canonical_player_spell_hit_aura_authority_like_cpp();
    let mut exact_traits = HashMap::new();
    for (spell_id, trait_definition_id) in traits {
        if spell_id <= 0
            || trait_definition_id <= 0
            || exact_traits.insert(spell_id, trait_definition_id).is_some()
        {
            let _ = session.mutate_player_spell_runtime_like_cpp(|runtime| {
                runtime.clear_trait_definition_ids_like_cpp();
            });
            return false;
        }
    }

    session
        .mutate_player_spell_runtime_like_cpp(|runtime| {
            runtime.replace_trait_definition_ids_like_cpp(exact_traits.into_iter().collect(), true);
        })
        .is_some()
}

pub(crate) fn set_complete_override_spells(
    session: &mut WorldSession,
    overrides: impl IntoIterator<Item = (i32, i32)>,
) -> bool {
    let mut exact_overrides = HashMap::<i32, BTreeSet<i32>>::new();
    for (overridden_spell_id, overriding_spell_id) in overrides {
        if overridden_spell_id <= 0 || overriding_spell_id <= 0 {
            let _ = session.mutate_player_spell_runtime_like_cpp(|runtime| {
                runtime.clear_override_spells_like_cpp();
            });
            return false;
        }
        exact_overrides
            .entry(overridden_spell_id)
            .or_default()
            .insert(overriding_spell_id);
    }

    session
        .mutate_player_spell_runtime_like_cpp(|runtime| {
            runtime.replace_override_spells_like_cpp(exact_overrides.into_iter().collect(), true);
        })
        .is_some()
}

pub(crate) fn spell_rows_loaded(session: &WorldSession) -> bool {
    wow_world_spell::with_player_spell_runtime_like_cpp(session, |r| r.rows_loaded_like_cpp())
        .unwrap_or(false)
}

pub(crate) fn apply_start_all_spells(
    session: &mut WorldSession,
    known_spells: &mut Vec<i32>,
) -> usize {
    let player_bootstrap = s12::player_bootstrap_catalogs_for_test_like_cpp(&session);
    super::continue_login_helpers::apply_start_all_spells_with_catalogs(
        session,
        &player_bootstrap,
        known_spells,
    )
}

pub(crate) fn fixture_replace_loaded_spells(
    session: &mut WorldSession,
    rows: impl IntoIterator<Item = RepresentedPlayerSpellLikeCpp>,
    complete: bool,
) -> bool {
    wow_world_spell::invalidate_represented_spell_acquisition_auxiliary_authority_like_cpp(session);
    let mut exact_rows = BTreeMap::new();
    for row in rows {
        if row.spell_id <= 0 || exact_rows.insert(row.spell_id, row).is_some() {
            wow_world_spell::invalidate_represented_player_spell_rows_like_cpp(session);
            return false;
        }
    }

    let fallback_rows = wow_world_spell::player_spell_runtime_snapshot_like_cpp(session)
        .map(|runtime| runtime.fallback_rows)
        .unwrap_or_default();
    for (&spell_id, &fallback) in &fallback_rows {
        let reconciled = if let Some(loaded) = exact_rows.get(&spell_id).copied() {
            let active = if loaded.disabled { loaded.active } else { true };
            let dependent_promoted = fallback.dependent && !loaded.dependent;
            RepresentedPlayerSpellLikeCpp {
                active,
                disabled: false,
                state: match loaded.state {
                    RepresentedPlayerSpellStateLikeCpp::New => {
                        RepresentedPlayerSpellStateLikeCpp::New
                    }
                    RepresentedPlayerSpellStateLikeCpp::Removed => {
                        RepresentedPlayerSpellStateLikeCpp::Changed
                    }
                    RepresentedPlayerSpellStateLikeCpp::Temporary => {
                        RepresentedPlayerSpellStateLikeCpp::New
                    }
                    _ if loaded.disabled || loaded.active != active || dependent_promoted => {
                        RepresentedPlayerSpellStateLikeCpp::Changed
                    }
                    _ => loaded.state,
                },
                dependent: loaded.dependent || fallback.dependent,
                ..loaded
            }
        } else {
            fallback
        };
        exact_rows.insert(spell_id, reconciled);
    }

    session
        .mutate_player_spell_runtime_like_cpp(|runtime| {
            runtime.replace_rows_like_cpp(
                exact_rows
                    .into_iter()
                    .map(|(id, row)| (id, canonical_player_spell_record_like_cpp(row)))
                    .collect(),
                complete,
            );
        })
        .is_some()
}

pub(crate) fn fixture_replace_spell_acq_runtime(
    session: &mut WorldSession,
    spell_rows: impl IntoIterator<Item = RepresentedPlayerSpellLikeCpp>,
    traits: impl IntoIterator<Item = (i32, i32)>,
    overrides: impl IntoIterator<Item = (i32, i32)>,
    skill_records: HashMap<u16, RepresentedPlayerSkillLikeCpp>,
    occupied_skill_slots: u16,
    non_durable_skill_tombstones: BTreeSet<u16>,
) -> bool {
    let owner = session.core.player_acquisition_owner_access_like_cpp();
    let result = wow_world_application::install_represented_spell_acquisition_runtime_like_cpp(
        &owner,
        &mut session.spell_state,
        spell_rows,
        traits,
        overrides,
        skill_records,
        occupied_skill_slots,
        non_durable_skill_tombstones,
        true,
        (
            &mut session
                .fixtures
                .progression
                .player_skill_test_fixture_like_cpp,
            &mut session.fixtures.progression.represented_enchanting_skill,
        ),
    );
    if result.is_ok() {
        session.sync_player_registry_state_like_cpp();
        true
    } else {
        false
    }
}

pub(crate) fn learn_dep_spell(session: &mut WorldSession, spell_id: i32) {
    wow_world_spell::learn_dependent_known_spell_like_cpp(session, spell_id)
}

pub(crate) fn resolved_known_spells(session: &WorldSession) -> Option<Vec<i32>> {
    wow_world_spell::resolved_known_spells_like_cpp(session)
}

pub(crate) fn known_spells(session: &WorldSession) -> Vec<i32> {
    wow_world_spell::known_spells_like_cpp(session)
}

pub(crate) fn set_complete_spell_rows(
    session: &mut WorldSession,
    rows: impl IntoIterator<Item = RepresentedPlayerSpellLikeCpp>,
) -> bool {
    wow_world_spell::set_complete_represented_player_spell_rows_like_cpp(session, rows)
}

pub(crate) fn replace_loaded_spell_rows(
    session: &mut WorldSession,
    rows: impl IntoIterator<Item = RepresentedPlayerSpellLikeCpp>,
    complete: bool,
) -> bool {
    wow_world_spell::replace_loaded_represented_player_spell_rows_like_cpp(session, rows, complete)
}

pub(crate) fn set_complete_spell_traits(
    session: &mut WorldSession,
    traits: impl IntoIterator<Item = (i32, i32)>,
) -> bool {
    wow_world_spell::set_complete_represented_spell_trait_definition_ids_like_cpp(session, traits)
}

pub(crate) fn load_talent_row_with_spells(
    session: &mut WorldSession,
    talent_tabs: &TalentTabStore,
    talent_id: u32,
    rank: u8,
    talent_group: u8,
    known_spells: &mut Vec<i32>,
    dependent_spells: &mut HashSet<i32>,
) -> bool {
    wow_world_spell::load_represented_talent_row_with_spell_side_effects_like_cpp(
        session,
        talent_tabs,
        talent_id,
        rank,
        talent_group,
        known_spells,
        dependent_spells,
    )
}
