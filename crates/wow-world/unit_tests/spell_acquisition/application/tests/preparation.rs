//! Preparation packets.
//!
//! Separated from tests.rs under #709.

use super::*;
use crate::handlers::test_support::session_helpers::{
    record_spell_acq_post_commit_action, rep_spell_acq_post_commit_actions,
};

#[test]
fn action_only_plan_publishes_without_preparing_a_durable_rewrite() {
    let unchanged = spell(100, PlayerSpellPersistenceStateLikeCpp::Unchanged);
    let source = snapshot(vec![unchanged]);
    let action =
        SpellAcquisitionPostCommitActionLikeCpp::UpdateLearnSpellQuestObjective { spell_id: 100 };
    let plan = SpellAcquisitionPlanFixtureLikeCpp {
        root: SpellAcquisitionRootLikeCpp::DirectLearn(100),
        source_snapshot: source.clone(),
        mutations: Vec::new(),
        spell_transitions: Vec::new(),
        skill_transitions: Vec::new(),
        override_transitions: Vec::new(),
        root_primary_profession_skill_ids: Vec::new(),
        publication_requirements: vec![
            SpellAcquisitionPublicationRequirementLikeCpp::UpdateLearnSpellQuestObjective {
                spell_id: 100,
            },
        ],
        profession_association_inputs: Vec::new(),
        post_commit_actions: vec![action.clone()],
        diagnostics: Vec::new(),
        resulting_snapshot: source.clone(),
    }
    .build();

    let PreparedPlayerSpellAcquisitionOutcomeLikeCpp::ActionsOnly(prepared) =
        prepare_player_spell_acquisition_like_cpp(&plan, &no_profession_changes(), &source)
            .expect("valid action-only plan")
    else {
        panic!("an action-only learn must not prepare durable replacement operations")
    };
    assert_eq!(prepared.runtime_snapshot, source);

    let (mut session, send_rx) = make_session();
    record_spell_acq_post_commit_action(
        &mut session,
        SpellAcquisitionPostCommitActionLikeCpp::UpdateMountCapability {
            skill_id: u32::from(crate::session::SKILL_RIDING_LIKE_CPP),
        },
    );
    apply_prepared_player_spell_acquisition_actions_like_cpp(&mut session, &prepared)
        .expect("publish action-only plan");
    assert_eq!(
        rep_spell_acq_post_commit_actions(&session),
        &[action],
        "the current acquisition batch replaces earlier retained intent instead of growing forever"
    );
    assert!(send_rx.is_empty());
}

#[test]
fn deleted_skill_tombstone_is_retained_only_in_runtime_after_save() {
    let existing = PlayerSkillAcquisitionRowLikeCpp {
        skill_id: 95,
        step: 1,
        value: 75,
        maximum: 75,
        profession_association: ProfessionAssociationInputLikeCpp::Unassigned,
        state: PlayerSkillPersistenceStateLikeCpp::Unchanged,
    };
    let deleted = PlayerSkillAcquisitionRowLikeCpp {
        skill_id: 95,
        step: 0,
        value: 0,
        maximum: 0,
        profession_association: ProfessionAssociationInputLikeCpp::Unassigned,
        state: PlayerSkillPersistenceStateLikeCpp::Deleted,
    };
    let mut source = snapshot(Vec::new());
    source.skills.push(existing);
    source.occupied_skill_slots = 1;
    let mut resulting = source.clone();
    resulting.skills[0] = deleted;
    let transition = PlannedSkillTransitionLikeCpp {
        skill_id: 95,
        before: Some(existing),
        after: deleted,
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
        root_primary_profession_skill_ids: Vec::new(),
        publication_requirements: Vec::new(),
        profession_association_inputs: vec![deleted],
        post_commit_actions: Vec::new(),
        diagnostics: Vec::new(),
        resulting_snapshot: resulting,
    }
    .build();

    let PreparedPlayerSpellAcquisitionOutcomeLikeCpp::Ready(prepared) =
        prepare_player_spell_acquisition_like_cpp(&plan, &no_profession_changes(), &source)
            .expect("valid deleted skill")
    else {
        panic!("expected ready deleted-skill plan")
    };
    assert!(prepared.durable_skills.is_empty());
    assert_eq!(
        prepared.non_durable_skill_tombstone_ids,
        BTreeSet::from([95])
    );
    assert_eq!(
        prepared.runtime_snapshot.skills[0].state,
        PlayerSkillPersistenceStateLikeCpp::Unchanged
    );
    assert_eq!(prepared.runtime_snapshot.skills[0].value, 0);
    assert_eq!(
        prepared.runtime_snapshot.non_durable_skill_tombstone_ids,
        vec![95]
    );

    let (mut session, _) = make_session();
    apply_prepared_player_spell_acquisition_like_cpp(&mut session, &prepared)
        .expect("apply committed deleted-skill snapshot");

    let saved_tombstone_source = prepared.runtime_snapshot.clone();
    let learned = spell(200, PlayerSpellPersistenceStateLikeCpp::New);
    let spell_transition = PlannedSpellTransitionLikeCpp {
        spell_id: 200,
        before: None,
        after: Some(learned),
        provenance: SpellAcquisitionProvenanceLikeCpp::Root {
            root: SpellAcquisitionRootLikeCpp::DirectLearn(200),
        },
    };
    let mut saved_tombstone_resulting = saved_tombstone_source.clone();
    saved_tombstone_resulting.spells.push(learned);
    let saved_tombstone_plan = SpellAcquisitionPlanFixtureLikeCpp {
        root: SpellAcquisitionRootLikeCpp::DirectLearn(200),
        source_snapshot: saved_tombstone_source.clone(),
        mutations: vec![PlannedAcquisitionMutationLikeCpp::Spell(
            spell_transition.clone(),
        )],
        spell_transitions: vec![spell_transition],
        skill_transitions: Vec::new(),
        override_transitions: Vec::new(),
        root_primary_profession_skill_ids: Vec::new(),
        publication_requirements: Vec::new(),
        profession_association_inputs: saved_tombstone_source.skills.clone(),
        post_commit_actions: Vec::new(),
        diagnostics: Vec::new(),
        resulting_snapshot: saved_tombstone_resulting,
    }
    .build();
    let PreparedPlayerSpellAcquisitionOutcomeLikeCpp::Ready(saved_tombstone_prepared) =
        prepare_player_spell_acquisition_like_cpp(
            &saved_tombstone_plan,
            &no_profession_changes(),
            &saved_tombstone_source,
        )
        .expect("an unrelated acquisition preserves the saved tombstone")
    else {
        panic!("expected ready plan with saved tombstone")
    };
    assert!(
        saved_tombstone_prepared.durable_skills.is_empty(),
        "an unrelated acquisition must not resurrect an already-saved zero skill row"
    );
    assert_eq!(
        saved_tombstone_prepared.non_durable_skill_tombstone_ids,
        BTreeSet::from([95])
    );

    let relearned = PlayerSkillAcquisitionRowLikeCpp {
        skill_id: 95,
        step: 1,
        value: 1,
        maximum: 75,
        profession_association: ProfessionAssociationInputLikeCpp::Unassigned,
        state: PlayerSkillPersistenceStateLikeCpp::Changed,
    };
    let relearn_source = prepared.runtime_snapshot.clone();
    let mut relearn_resulting = relearn_source.clone();
    relearn_resulting.skills[0] = relearned;
    relearn_resulting.non_durable_skill_tombstone_ids.clear();
    let relearn_transition = PlannedSkillTransitionLikeCpp {
        skill_id: 95,
        before: Some(relearn_source.skills[0]),
        after: relearned,
        provenance: SpellAcquisitionProvenanceLikeCpp::Root {
            root: SpellAcquisitionRootLikeCpp::DirectLearn(101),
        },
    };
    let relearn_plan = SpellAcquisitionPlanFixtureLikeCpp {
        root: SpellAcquisitionRootLikeCpp::DirectLearn(101),
        source_snapshot: relearn_source.clone(),
        mutations: vec![PlannedAcquisitionMutationLikeCpp::Skill(
            relearn_transition.clone(),
        )],
        spell_transitions: Vec::new(),
        skill_transitions: vec![relearn_transition],
        override_transitions: Vec::new(),
        root_primary_profession_skill_ids: Vec::new(),
        publication_requirements: Vec::new(),
        profession_association_inputs: vec![relearned],
        post_commit_actions: Vec::new(),
        diagnostics: Vec::new(),
        resulting_snapshot: relearn_resulting,
    }
    .build();
    let PreparedPlayerSpellAcquisitionOutcomeLikeCpp::Ready(relearn_prepared) =
        prepare_player_spell_acquisition_like_cpp(
            &relearn_plan,
            &no_profession_changes(),
            &relearn_source,
        )
        .expect("C++ SetSkill reactivates a saved deleted skill")
    else {
        panic!("expected ready relearn plan")
    };

    apply_prepared_player_spell_acquisition_before_save_like_cpp(&mut session, &relearn_prepared)
        .expect("saved tombstone must not block relearning the skill");
    assert!(
        !crate::handlers::test_support::session_helpers::skill_non_durable_tombstones(&session)
            .contains(&95)
    );
    assert_eq!(
        crate::handlers::test_support::session_shim_helpers_11::player_skill_records_like_cpp(
            &session
        )[&95]
            .value,
        1
    );
    assert_eq!(
        crate::handlers::test_support::session_shim_helpers_11::player_skill_records_like_cpp(
            &session
        )[&95]
            .state,
        crate::session::RepresentedPlayerSkillStateLikeCpp::Changed
    );
}

#[test]
fn committed_skill_snapshot_refreshes_enchanting_runtime_projection() {
    let enchanting = PlayerSkillAcquisitionRowLikeCpp {
        skill_id: crate::session::SKILL_ENCHANTING_LIKE_CPP.into(),
        step: 2,
        value: 150,
        maximum: 225,
        profession_association: ProfessionAssociationInputLikeCpp::Slot(0),
        state: PlayerSkillPersistenceStateLikeCpp::New,
    };
    let source = snapshot(Vec::new());
    let mut resulting = source.clone();
    resulting.skills.push(enchanting);
    resulting.occupied_skill_slots = 1;
    resulting.primary_profession_skill_ids = vec![enchanting.skill_id];
    let transition = PlannedSkillTransitionLikeCpp {
        skill_id: enchanting.skill_id,
        before: None,
        after: enchanting,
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
        root_primary_profession_skill_ids: vec![enchanting.skill_id],
        publication_requirements: Vec::new(),
        profession_association_inputs: vec![enchanting],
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
        new_professions: vec![crate::profession::PlannedPrimaryProfessionLikeCpp {
            skill_id: enchanting.skill_id,
            equipment_slot: Some(PrimaryProfessionEquipmentSlotLikeCpp::First),
        }],
        slot_normalizations: Vec::new(),
    };
    let PreparedPlayerSpellAcquisitionOutcomeLikeCpp::Ready(prepared) =
        prepare_player_spell_acquisition_like_cpp(&plan, &profession_plan, &source)
            .expect("valid enchanting acquisition")
    else {
        panic!("expected ready enchanting plan")
    };

    let (mut session, _) = make_session();
    apply_prepared_player_spell_acquisition_like_cpp(&mut session, &prepared)
        .expect("apply committed enchanting snapshot");
    assert_eq!(
        session.fixtures.progression.represented_enchanting_skill,
        150
    );
}
