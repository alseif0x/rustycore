// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Session-free spell-acquisition application preparation, validation, and
//! shallow-fallback tests migrated from `wow-world` under `#1441` T1.

use std::collections::BTreeMap;

use crate::profession::{
    PlannedPrimaryProfessionLikeCpp, PrimaryProfessionCapacityPlanErrorLikeCpp,
    PrimaryProfessionCapacityPlanLikeCpp, PrimaryProfessionEquipmentSlotLikeCpp,
};
use crate::{
    PlayerSpellAcquisitionPrepareErrorLikeCpp, PreparedPlayerSpellAcquisitionOutcomeLikeCpp,
    may_shallow_fallback_after_profession_plan_error_like_cpp,
    player_spell_acquisition_persistence_request_like_cpp,
    prepare_player_spell_acquisition_like_cpp,
};
use wow_persistence::{
    PlayerSpellAcquisitionDurableOperationLikeCpp,
    PlayerSpellAcquisitionSpellRowLikeCpp as DurablePlayerSpellRowLikeCpp,
};
use wow_spell_acquisition::test_fixtures::SpellAcquisitionPlanFixtureLikeCpp;
use wow_spell_acquisition::{
    PlannedAcquisitionMutationLikeCpp, PlannedSkillTransitionLikeCpp,
    PlannedSpellTransitionLikeCpp, PlayerAcquisitionLifecycleLikeCpp,
    PlayerSkillAcquisitionRowLikeCpp, PlayerSkillPersistenceStateLikeCpp,
    PlayerSpellAcquisitionRowLikeCpp, PlayerSpellAcquisitionSnapshotLikeCpp,
    PlayerSpellPersistenceStateLikeCpp, ProfessionAssociationInputLikeCpp,
    SpellAcquisitionDiagnosticLikeCpp, SpellAcquisitionPlanLikeCpp,
    SpellAcquisitionPostCommitActionLikeCpp, SpellAcquisitionProvenanceLikeCpp,
    SpellAcquisitionPublicationRequirementLikeCpp, SpellAcquisitionRootLikeCpp,
};

fn snapshot(
    spells: Vec<PlayerSpellAcquisitionRowLikeCpp>,
) -> PlayerSpellAcquisitionSnapshotLikeCpp {
    PlayerSpellAcquisitionSnapshotLikeCpp {
        character_guid: Some(wow_core::ObjectGuid::create_player(1, 42)),
        spells,
        skills: Vec::new(),
        occupied_skill_slots: 0,
        overrides: Vec::new(),
        primary_profession_skill_ids: Vec::new(),
        non_durable_skill_tombstone_ids: Vec::new(),
        race: 1,
        class: 1,
        level: 80,
        lifecycle: PlayerAcquisitionLifecycleLikeCpp::InWorld,
        future_player_condition_resolutions: Vec::new(),
        cast_resolutions: BTreeMap::new(),
    }
}

fn spell(
    spell_id: u32,
    state: PlayerSpellPersistenceStateLikeCpp,
) -> PlayerSpellAcquisitionRowLikeCpp {
    PlayerSpellAcquisitionRowLikeCpp {
        spell_id,
        active: true,
        disabled: false,
        dependent: false,
        favorite: false,
        trait_definition_id: None,
        state,
    }
}

fn no_profession_changes() -> PrimaryProfessionCapacityPlanLikeCpp {
    PrimaryProfessionCapacityPlanLikeCpp {
        configured_max: 2,
        used_before: 0,
        free_before: 2,
        existing_professions: Vec::new(),
        new_professions: Vec::new(),
        slot_normalizations: Vec::new(),
    }
}

fn direct_learn_actions(
    spell_id: u32,
    favorite: bool,
    suppress_messaging: bool,
) -> Vec<SpellAcquisitionPostCommitActionLikeCpp> {
    vec![
        SpellAcquisitionPostCommitActionLikeCpp::UpdateLearnOrKnowSpellCriteria { spell_id },
        SpellAcquisitionPostCommitActionLikeCpp::LearnedSpell {
            spell_id,
            favorite,
            suppress_messaging,
        },
        SpellAcquisitionPostCommitActionLikeCpp::UpdateLearnSpellQuestObjective { spell_id },
    ]
}

fn direct_learn_requirements(
    spell_id: u32,
    favorite: bool,
    suppress_messaging: bool,
) -> Vec<SpellAcquisitionPublicationRequirementLikeCpp> {
    vec![
        SpellAcquisitionPublicationRequirementLikeCpp::UpdateLearnOrKnowSpellCriteria { spell_id },
        SpellAcquisitionPublicationRequirementLikeCpp::LearnedSpell {
            spell_id,
            favorite,
            suppress_messaging,
        },
        SpellAcquisitionPublicationRequirementLikeCpp::UpdateLearnSpellQuestObjective { spell_id },
    ]
}

fn direct_learn_plan() -> (
    PlayerSpellAcquisitionSnapshotLikeCpp,
    SpellAcquisitionPlanLikeCpp,
) {
    let source = snapshot(Vec::new());
    let learned = spell(100, PlayerSpellPersistenceStateLikeCpp::New);
    let transition = PlannedSpellTransitionLikeCpp {
        spell_id: 100,
        before: None,
        after: Some(learned),
        provenance: SpellAcquisitionProvenanceLikeCpp::Root {
            root: SpellAcquisitionRootLikeCpp::DirectLearn(100),
        },
    };
    let plan = SpellAcquisitionPlanFixtureLikeCpp {
        root: SpellAcquisitionRootLikeCpp::DirectLearn(100),
        source_snapshot: source.clone(),
        mutations: vec![PlannedAcquisitionMutationLikeCpp::Spell(transition.clone())],
        spell_transitions: vec![transition],
        skill_transitions: Vec::new(),
        override_transitions: Vec::new(),
        root_primary_profession_skill_ids: Vec::new(),
        publication_requirements: direct_learn_requirements(100, false, false),
        profession_association_inputs: Vec::new(),
        post_commit_actions: direct_learn_actions(100, false, false),
        diagnostics: Vec::new(),
        resulting_snapshot: snapshot(vec![learned]),
    }
    .build();
    (source, plan)
}

#[test]
fn prepared_plan_replays_causal_stream_and_normalizes_post_save_state() {
    let source = snapshot(Vec::new());
    let learned = spell(100, PlayerSpellPersistenceStateLikeCpp::New);
    let transition = PlannedSpellTransitionLikeCpp {
        spell_id: 100,
        before: None,
        after: Some(learned),
        provenance: SpellAcquisitionProvenanceLikeCpp::Root {
            root: SpellAcquisitionRootLikeCpp::DirectLearn(100),
        },
    };
    let resulting = snapshot(vec![learned]);
    let plan = SpellAcquisitionPlanFixtureLikeCpp {
        root: SpellAcquisitionRootLikeCpp::DirectLearn(100),
        source_snapshot: source.clone(),
        mutations: vec![PlannedAcquisitionMutationLikeCpp::Spell(transition.clone())],
        spell_transitions: vec![transition],
        skill_transitions: Vec::new(),
        override_transitions: Vec::new(),
        root_primary_profession_skill_ids: Vec::new(),
        publication_requirements: direct_learn_requirements(100, false, false),
        profession_association_inputs: Vec::new(),
        post_commit_actions: direct_learn_actions(100, false, false),
        diagnostics: Vec::new(),
        resulting_snapshot: resulting,
    }
    .build();

    let PreparedPlayerSpellAcquisitionOutcomeLikeCpp::Ready(prepared) =
        prepare_player_spell_acquisition_like_cpp(&plan, &no_profession_changes(), &source)
            .expect("valid plan")
    else {
        panic!("expected a prepared mutation")
    };
    assert_eq!(prepared.durable_spells.len(), 1);
    assert_eq!(
        prepared.pending_save_runtime_snapshot.spells[0].state,
        PlayerSpellPersistenceStateLikeCpp::New,
        "C++ LearnSpell keeps the new row dirty until Player::SaveToDB"
    );
    assert_eq!(
        prepared.runtime_snapshot.spells[0].state,
        PlayerSpellPersistenceStateLikeCpp::Unchanged
    );
    assert_eq!(
        prepare_player_spell_acquisition_like_cpp(
            &plan,
            &no_profession_changes(),
            &prepared.runtime_snapshot,
        ),
        Ok(PreparedPlayerSpellAcquisitionOutcomeLikeCpp::AlreadyApplied)
    );
}

#[test]
fn prepared_plan_builds_one_deterministic_full_replacement_transaction() {
    let source = snapshot(Vec::new());
    let mut learned = spell(100, PlayerSpellPersistenceStateLikeCpp::New);
    learned.favorite = true;
    learned.trait_definition_id = Some(7);
    let transition = PlannedSpellTransitionLikeCpp {
        spell_id: 100,
        before: None,
        after: Some(learned),
        provenance: SpellAcquisitionProvenanceLikeCpp::Root {
            root: SpellAcquisitionRootLikeCpp::DirectLearn(100),
        },
    };
    let plan = SpellAcquisitionPlanFixtureLikeCpp {
        root: SpellAcquisitionRootLikeCpp::DirectLearn(100),
        source_snapshot: source.clone(),
        mutations: vec![PlannedAcquisitionMutationLikeCpp::Spell(transition.clone())],
        spell_transitions: vec![transition],
        skill_transitions: Vec::new(),
        override_transitions: Vec::new(),
        root_primary_profession_skill_ids: Vec::new(),
        publication_requirements: direct_learn_requirements(100, true, true),
        profession_association_inputs: Vec::new(),
        post_commit_actions: direct_learn_actions(100, true, true),
        diagnostics: Vec::new(),
        resulting_snapshot: snapshot(vec![learned]),
    }
    .build();
    let PreparedPlayerSpellAcquisitionOutcomeLikeCpp::Ready(prepared) =
        prepare_player_spell_acquisition_like_cpp(&plan, &no_profession_changes(), &source)
            .expect("valid plan")
    else {
        panic!("expected ready plan")
    };

    assert_eq!(
        prepared.durable_operations,
        vec![
            PlayerSpellAcquisitionDurableOperationLikeCpp::LockCharacter,
            PlayerSpellAcquisitionDurableOperationLikeCpp::DeleteSpells,
            PlayerSpellAcquisitionDurableOperationLikeCpp::DeleteFavoriteSpells,
            PlayerSpellAcquisitionDurableOperationLikeCpp::DeleteSkills,
            PlayerSpellAcquisitionDurableOperationLikeCpp::InsertSpell(
                DurablePlayerSpellRowLikeCpp {
                    spell_id: 100,
                    active: true,
                    disabled: false,
                }
            ),
            PlayerSpellAcquisitionDurableOperationLikeCpp::InsertFavoriteSpell(100),
        ]
    );
    let request =
        player_spell_acquisition_persistence_request_like_cpp(42, &prepared, 100, 80, [9; 16])
            .expect("the validated plan has one complete SQLx-free request");
    assert_eq!(request.player_guid, 42);
    assert_eq!(request.money_before, 100);
    assert_eq!(request.money_after, 80);
    assert_eq!(request.operation_token, [9; 16]);
    assert_eq!(request.operations, prepared.durable_operations);
    assert_eq!(request.resulting_authority.spells, prepared.durable_spells);
}

#[test]
fn profession_capacity_assignment_is_applied_to_durable_and_runtime_rows() {
    const PROFESSION: u32 = 164;
    let source = snapshot(Vec::new());
    let learned_skill = PlayerSkillAcquisitionRowLikeCpp {
        skill_id: PROFESSION,
        step: 1,
        value: 1,
        maximum: 75,
        profession_association: ProfessionAssociationInputLikeCpp::Unassigned,
        state: PlayerSkillPersistenceStateLikeCpp::New,
    };
    let transition = PlannedSkillTransitionLikeCpp {
        skill_id: PROFESSION,
        before: None,
        after: learned_skill,
        provenance: SpellAcquisitionProvenanceLikeCpp::Root {
            root: SpellAcquisitionRootLikeCpp::DirectLearn(100),
        },
    };
    let mut resulting = source.clone();
    resulting.skills.push(learned_skill);
    resulting.occupied_skill_slots = 1;
    resulting.primary_profession_skill_ids = vec![PROFESSION];
    let plan = SpellAcquisitionPlanFixtureLikeCpp {
        root: SpellAcquisitionRootLikeCpp::DirectLearn(100),
        source_snapshot: source.clone(),
        mutations: vec![PlannedAcquisitionMutationLikeCpp::Skill(transition.clone())],
        spell_transitions: Vec::new(),
        skill_transitions: vec![transition],
        override_transitions: Vec::new(),
        root_primary_profession_skill_ids: vec![PROFESSION],
        publication_requirements: Vec::new(),
        profession_association_inputs: vec![learned_skill],
        post_commit_actions: Vec::new(),
        diagnostics: Vec::new(),
        resulting_snapshot: resulting,
    }
    .build();
    let profession_plan = PrimaryProfessionCapacityPlanLikeCpp {
        configured_max: 2,
        used_before: 0,
        free_before: 2,
        existing_professions: Vec::new(),
        new_professions: vec![PlannedPrimaryProfessionLikeCpp {
            skill_id: PROFESSION,
            equipment_slot: Some(PrimaryProfessionEquipmentSlotLikeCpp::First),
        }],
        slot_normalizations: Vec::new(),
    };

    let PreparedPlayerSpellAcquisitionOutcomeLikeCpp::Ready(prepared) =
        prepare_player_spell_acquisition_like_cpp(&plan, &profession_plan, &source)
            .expect("valid profession assignment")
    else {
        panic!("expected ready profession plan")
    };
    assert_eq!(prepared.durable_skills[0].profession_slot, 0);
    assert_eq!(
        prepared.runtime_snapshot.skills[0].profession_association,
        ProfessionAssociationInputLikeCpp::Slot(0)
    );
}

#[test]
fn required_learning_publications_cannot_be_omitted() {
    let (source, plan) = direct_learn_plan();
    prepare_player_spell_acquisition_like_cpp(&plan, &no_profession_changes(), &source)
        .expect("complete publication tape is valid");

    for omitted_index in 0..plan.post_commit_actions.len() {
        let mut omitted = plan.clone();
        omitted.post_commit_actions.remove(omitted_index);
        assert!(matches!(
            prepare_player_spell_acquisition_like_cpp(&omitted, &no_profession_changes(), &source),
            Err(
                PlayerSpellAcquisitionPrepareErrorLikeCpp::PostCommitActionCausalityMismatch { .. }
            )
        ));
    }
}

#[test]
fn skill_line_criteria_require_exact_occurrence_identity_and_cardinality() {
    let (source, mut plan) = direct_learn_plan();
    plan.publication_requirements_for_test_like_cpp().splice(
        0..0,
        [
            SpellAcquisitionPublicationRequirementLikeCpp::UpdateLearnTradeskillSkillLineCriteria {
                source_spell_id: 100,
                skill_id: 164,
            },
            SpellAcquisitionPublicationRequirementLikeCpp::UpdateLearnSpellFromSkillLineCriteria {
                source_spell_id: 100,
                skill_id: 164,
            },
        ],
    );
    plan.post_commit_actions.splice(
        0..0,
        [
            SpellAcquisitionPostCommitActionLikeCpp::UpdateLearnTradeskillSkillLineCriteria {
                source_spell_id: 100,
                skill_id: 164,
            },
            SpellAcquisitionPostCommitActionLikeCpp::UpdateLearnSpellFromSkillLineCriteria {
                source_spell_id: 100,
                skill_id: 164,
            },
        ],
    );
    prepare_player_spell_acquisition_like_cpp(&plan, &no_profession_changes(), &source)
        .expect("the exact C++ SkillLineAbility occurrence is valid");

    let mut wrong_skill = plan.clone();
    for action in &mut wrong_skill.post_commit_actions[..2] {
        match action {
            SpellAcquisitionPostCommitActionLikeCpp::UpdateLearnTradeskillSkillLineCriteria {
                skill_id,
                ..
            }
            | SpellAcquisitionPostCommitActionLikeCpp::UpdateLearnSpellFromSkillLineCriteria {
                skill_id,
                ..
            } => *skill_id = 165,
            _ => unreachable!(),
        }
    }
    assert!(
        prepare_player_spell_acquisition_like_cpp(&wrong_skill, &no_profession_changes(), &source)
            .is_err()
    );

    let mut duplicated = plan.clone();
    duplicated
        .post_commit_actions
        .splice(2..2, plan.post_commit_actions[..2].iter().cloned());
    assert!(
        prepare_player_spell_acquisition_like_cpp(&duplicated, &no_profession_changes(), &source)
            .is_err()
    );

    let mut omitted = plan.clone();
    omitted.post_commit_actions.drain(..2);
    assert!(
        prepare_player_spell_acquisition_like_cpp(&omitted, &no_profession_changes(), &source)
            .is_err()
    );
}

#[test]
fn profession_plan_cannot_omit_an_existing_primary_profession() {
    const EXISTING: u32 = 164;
    const NEW: u32 = 165;
    let existing = PlayerSkillAcquisitionRowLikeCpp {
        skill_id: EXISTING,
        step: 1,
        value: 75,
        maximum: 75,
        profession_association: ProfessionAssociationInputLikeCpp::Slot(0),
        state: PlayerSkillPersistenceStateLikeCpp::Unchanged,
    };
    let learned = PlayerSkillAcquisitionRowLikeCpp {
        skill_id: NEW,
        step: 1,
        value: 1,
        maximum: 75,
        profession_association: ProfessionAssociationInputLikeCpp::Slot(1),
        state: PlayerSkillPersistenceStateLikeCpp::New,
    };
    let mut source = snapshot(Vec::new());
    source.skills = vec![existing];
    source.occupied_skill_slots = 1;
    source.primary_profession_skill_ids = vec![EXISTING];
    let mut resulting = source.clone();
    resulting.skills.push(learned);
    resulting.occupied_skill_slots = 2;
    resulting.primary_profession_skill_ids = vec![EXISTING, NEW];
    let transition = PlannedSkillTransitionLikeCpp {
        skill_id: NEW,
        before: None,
        after: learned,
        provenance: SpellAcquisitionProvenanceLikeCpp::Root {
            root: SpellAcquisitionRootLikeCpp::DirectLearn(100),
        },
    };
    let plan = SpellAcquisitionPlanFixtureLikeCpp {
        root: SpellAcquisitionRootLikeCpp::DirectLearn(100),
        source_snapshot: source.clone(),
        mutations: vec![PlannedAcquisitionMutationLikeCpp::Skill(transition.clone())],
        spell_transitions: Vec::new(),
        skill_transitions: vec![transition],
        override_transitions: Vec::new(),
        root_primary_profession_skill_ids: vec![NEW],
        publication_requirements: Vec::new(),
        profession_association_inputs: vec![existing, learned],
        post_commit_actions: Vec::new(),
        diagnostics: Vec::new(),
        resulting_snapshot: resulting,
    }
    .build();
    let omitted_existing = PrimaryProfessionCapacityPlanLikeCpp {
        configured_max: 2,
        used_before: 0,
        free_before: 2,
        existing_professions: Vec::new(),
        new_professions: vec![PlannedPrimaryProfessionLikeCpp {
            skill_id: NEW,
            equipment_slot: Some(PrimaryProfessionEquipmentSlotLikeCpp::First),
        }],
        slot_normalizations: Vec::new(),
    };

    assert_eq!(
        prepare_player_spell_acquisition_like_cpp(&plan, &omitted_existing, &source),
        Err(
            PlayerSpellAcquisitionPrepareErrorLikeCpp::ProfessionPlanMismatch(
                "complete existing profession membership"
            )
        )
    );
}

#[test]
fn prepared_plan_rejects_stale_or_tampered_authority_before_sql() {
    let source = snapshot(Vec::new());
    let learned = spell(100, PlayerSpellPersistenceStateLikeCpp::New);
    let transition = PlannedSpellTransitionLikeCpp {
        spell_id: 100,
        before: None,
        after: Some(learned),
        provenance: SpellAcquisitionProvenanceLikeCpp::Root {
            root: SpellAcquisitionRootLikeCpp::DirectLearn(100),
        },
    };
    let mut plan = SpellAcquisitionPlanFixtureLikeCpp {
        root: SpellAcquisitionRootLikeCpp::DirectLearn(100),
        source_snapshot: source.clone(),
        mutations: vec![PlannedAcquisitionMutationLikeCpp::Spell(transition.clone())],
        spell_transitions: vec![transition],
        skill_transitions: Vec::new(),
        override_transitions: Vec::new(),
        root_primary_profession_skill_ids: Vec::new(),
        publication_requirements: direct_learn_requirements(100, false, false),
        profession_association_inputs: Vec::new(),
        post_commit_actions: direct_learn_actions(100, false, false),
        diagnostics: Vec::new(),
        resulting_snapshot: snapshot(vec![learned]),
    }
    .build();
    let stale = snapshot(vec![spell(
        99,
        PlayerSpellPersistenceStateLikeCpp::Unchanged,
    )]);
    assert_eq!(
        prepare_player_spell_acquisition_like_cpp(&plan, &no_profession_changes(), &stale),
        Err(PlayerSpellAcquisitionPrepareErrorLikeCpp::StaleSnapshot)
    );

    plan.spell_transitions.clear();
    assert_eq!(
        prepare_player_spell_acquisition_like_cpp(&plan, &no_profession_changes(), &source),
        Err(
            PlayerSpellAcquisitionPrepareErrorLikeCpp::TypedProjectionMismatch("spell_transitions")
        )
    );
}

#[test]
fn learned_action_must_match_the_final_favorite_row() {
    let source = snapshot(Vec::new());
    let learned = spell(100, PlayerSpellPersistenceStateLikeCpp::New);
    let transition = PlannedSpellTransitionLikeCpp {
        spell_id: 100,
        before: None,
        after: Some(learned),
        provenance: SpellAcquisitionProvenanceLikeCpp::Root {
            root: SpellAcquisitionRootLikeCpp::DirectLearn(100),
        },
    };
    let plan = SpellAcquisitionPlanFixtureLikeCpp {
        root: SpellAcquisitionRootLikeCpp::DirectLearn(100),
        source_snapshot: source.clone(),
        mutations: vec![PlannedAcquisitionMutationLikeCpp::Spell(transition.clone())],
        spell_transitions: vec![transition],
        skill_transitions: Vec::new(),
        override_transitions: Vec::new(),
        root_primary_profession_skill_ids: Vec::new(),
        publication_requirements: vec![
            SpellAcquisitionPublicationRequirementLikeCpp::LearnedSpell {
                spell_id: 100,
                favorite: true,
                suppress_messaging: false,
            },
        ],
        profession_association_inputs: Vec::new(),
        post_commit_actions: vec![SpellAcquisitionPostCommitActionLikeCpp::LearnedSpell {
            spell_id: 100,
            favorite: true,
            suppress_messaging: false,
        }],
        diagnostics: Vec::new(),
        resulting_snapshot: snapshot(vec![learned]),
    }
    .build();
    assert_eq!(
        prepare_player_spell_acquisition_like_cpp(&plan, &no_profession_changes(), &source),
        Err(PlayerSpellAcquisitionPrepareErrorLikeCpp::LearnedActionRowMismatch(100))
    );
}

#[test]
fn learned_action_requires_a_causal_learning_transition() {
    let unchanged = spell(100, PlayerSpellPersistenceStateLikeCpp::Unchanged);
    let source = snapshot(vec![unchanged]);
    let plan = SpellAcquisitionPlanFixtureLikeCpp {
        root: SpellAcquisitionRootLikeCpp::DirectLearn(100),
        source_snapshot: source.clone(),
        mutations: Vec::new(),
        spell_transitions: Vec::new(),
        skill_transitions: Vec::new(),
        override_transitions: Vec::new(),
        root_primary_profession_skill_ids: Vec::new(),
        publication_requirements: vec![
            SpellAcquisitionPublicationRequirementLikeCpp::LearnedSpell {
                spell_id: 100,
                favorite: false,
                suppress_messaging: false,
            },
        ],
        profession_association_inputs: Vec::new(),
        post_commit_actions: vec![SpellAcquisitionPostCommitActionLikeCpp::LearnedSpell {
            spell_id: 100,
            favorite: false,
            suppress_messaging: false,
        }],
        diagnostics: Vec::new(),
        resulting_snapshot: source.clone(),
    }
    .build();

    assert_eq!(
        prepare_player_spell_acquisition_like_cpp(&plan, &no_profession_changes(), &source),
        Err(PlayerSpellAcquisitionPrepareErrorLikeCpp::LearnedActionRowMismatch(100))
    );
}

#[test]
fn learned_transition_evidence_is_consumed_once() {
    let source = snapshot(Vec::new());
    let learned = spell(100, PlayerSpellPersistenceStateLikeCpp::New);
    let transition = PlannedSpellTransitionLikeCpp {
        spell_id: 100,
        before: None,
        after: Some(learned),
        provenance: SpellAcquisitionProvenanceLikeCpp::Root {
            root: SpellAcquisitionRootLikeCpp::DirectLearn(100),
        },
    };
    let duplicate = SpellAcquisitionPostCommitActionLikeCpp::LearnedSpell {
        spell_id: 100,
        favorite: false,
        suppress_messaging: false,
    };
    let plan = SpellAcquisitionPlanFixtureLikeCpp {
        root: SpellAcquisitionRootLikeCpp::DirectLearn(100),
        source_snapshot: source.clone(),
        mutations: vec![PlannedAcquisitionMutationLikeCpp::Spell(transition.clone())],
        spell_transitions: vec![transition],
        skill_transitions: Vec::new(),
        override_transitions: Vec::new(),
        root_primary_profession_skill_ids: Vec::new(),
        publication_requirements: vec![
            SpellAcquisitionPublicationRequirementLikeCpp::LearnedSpell {
                spell_id: 100,
                favorite: false,
                suppress_messaging: false,
            },
            SpellAcquisitionPublicationRequirementLikeCpp::LearnedSpell {
                spell_id: 100,
                favorite: false,
                suppress_messaging: false,
            },
        ],
        profession_association_inputs: Vec::new(),
        post_commit_actions: vec![duplicate.clone(), duplicate],
        diagnostics: Vec::new(),
        resulting_snapshot: snapshot(vec![learned]),
    }
    .build();

    assert_eq!(
        prepare_player_spell_acquisition_like_cpp(&plan, &no_profession_changes(), &source),
        Err(PlayerSpellAcquisitionPrepareErrorLikeCpp::LearnedActionRowMismatch(100))
    );
}

#[test]
fn dual_wield_diagnostic_cannot_replace_live_cast_effect_authority() {
    let source = snapshot(Vec::new());
    let plan = SpellAcquisitionPlanFixtureLikeCpp {
        root: SpellAcquisitionRootLikeCpp::DirectLearn(100),
        source_snapshot: source.clone(),
        mutations: Vec::new(),
        spell_transitions: Vec::new(),
        skill_transitions: Vec::new(),
        override_transitions: Vec::new(),
        root_primary_profession_skill_ids: Vec::new(),
        publication_requirements: Vec::new(),
        profession_association_inputs: Vec::new(),
        post_commit_actions: vec![SpellAcquisitionPostCommitActionLikeCpp::GrantDualWield {
            source_spell_id: 100,
            effect_record_id: 7,
            effect_index: 0,
        }],
        diagnostics: vec![
            SpellAcquisitionDiagnosticLikeCpp::DualWieldEffectProjected {
                spell_id: 100,
                effect_record_id: 7,
                effect_index: 0,
            },
        ],
        resulting_snapshot: source.clone(),
    }
    .build();

    assert_eq!(
        prepare_player_spell_acquisition_like_cpp(&plan, &no_profession_changes(), &source),
        Err(
            PlayerSpellAcquisitionPrepareErrorLikeCpp::PostCommitActionCausalityMismatch {
                action: "GrantDualWield",
                id: 100,
            }
        )
    );
}

#[test]
fn unrelated_publication_actions_are_rejected_before_application() {
    let source = snapshot(Vec::new());
    let learned = spell(100, PlayerSpellPersistenceStateLikeCpp::New);
    let transition = PlannedSpellTransitionLikeCpp {
        spell_id: 100,
        before: None,
        after: Some(learned),
        provenance: SpellAcquisitionProvenanceLikeCpp::Root {
            root: SpellAcquisitionRootLikeCpp::DirectLearn(100),
        },
    };
    let base_plan = SpellAcquisitionPlanFixtureLikeCpp {
        root: SpellAcquisitionRootLikeCpp::DirectLearn(100),
        source_snapshot: source.clone(),
        mutations: vec![PlannedAcquisitionMutationLikeCpp::Spell(transition.clone())],
        spell_transitions: vec![transition],
        skill_transitions: Vec::new(),
        override_transitions: Vec::new(),
        root_primary_profession_skill_ids: Vec::new(),
        publication_requirements: Vec::new(),
        profession_association_inputs: Vec::new(),
        post_commit_actions: Vec::new(),
        diagnostics: Vec::new(),
        resulting_snapshot: snapshot(vec![learned]),
    }
    .build();
    let unrelated_actions = [
        SpellAcquisitionPostCommitActionLikeCpp::UnlearnedSpell { spell_id: 999 },
        SpellAcquisitionPostCommitActionLikeCpp::SupersededSpell {
            old_spell_id: 999,
            new_spell_id: 100,
        },
        SpellAcquisitionPostCommitActionLikeCpp::RefreshPassive { spell_id: 999 },
        SpellAcquisitionPostCommitActionLikeCpp::UpdateLearnSpellQuestObjective { spell_id: 999 },
        SpellAcquisitionPostCommitActionLikeCpp::UpdateLearnOrKnowSpellCriteria { spell_id: 999 },
        SpellAcquisitionPostCommitActionLikeCpp::GrantDualWield {
            source_spell_id: 999,
            effect_record_id: 1,
            effect_index: 0,
        },
        SpellAcquisitionPostCommitActionLikeCpp::GrantDualWield {
            source_spell_id: 100,
            effect_record_id: 1,
            effect_index: 0,
        },
        SpellAcquisitionPostCommitActionLikeCpp::UpdateLearnTradeskillSkillLineCriteria {
            source_spell_id: 999,
            skill_id: 164,
        },
        SpellAcquisitionPostCommitActionLikeCpp::UpdateMountCapability { skill_id: 164 },
        SpellAcquisitionPostCommitActionLikeCpp::UpdateSkillRaisedCriteria { skill_id: 164 },
    ];

    for action in unrelated_actions {
        let mut plan = base_plan.clone();
        plan.post_commit_actions = vec![action.clone()];
        assert!(
            matches!(
                prepare_player_spell_acquisition_like_cpp(&plan, &no_profession_changes(), &source),
                Err(
                    PlayerSpellAcquisitionPrepareErrorLikeCpp::PostCommitActionCausalityMismatch { .. }
                )
            ),
            "unrelated action reached the prepared boundary: {action:?}"
        );
    }
}

#[test]
fn learn_spell_capacity_rejection_cannot_enter_shallow_fallback() {
    assert!(!may_shallow_fallback_after_profession_plan_error_like_cpp(
        PrimaryProfessionCapacityPlanErrorLikeCpp::CapacityExceeded {
            configured_max: 2,
            used: 2,
            requested_new: 1,
        },
    ));
    assert!(may_shallow_fallback_after_profession_plan_error_like_cpp(
        PrimaryProfessionCapacityPlanErrorLikeCpp::MissingPlayerSkillSnapshot,
    ));
    assert!(!may_shallow_fallback_after_profession_plan_error_like_cpp(
        PrimaryProfessionCapacityPlanErrorLikeCpp::InvalidConfiguredMaximum { configured: 3 },
    ));
}
