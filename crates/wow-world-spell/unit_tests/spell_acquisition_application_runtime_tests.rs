// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Session-free spell-acquisition durable fault-boundary and generic runtime
//! publication tests migrated from `wow-world` under `#1441` T1.

use std::collections::{BTreeMap, BTreeSet};

use crate::profession::PrimaryProfessionCapacityPlanLikeCpp;
use crate::{
    PlayerSpellAcquisitionPublicationFaultPointLikeCpp,
    PlayerSpellAcquisitionRuntimeApplyErrorLikeCpp, PlayerSpellAcquisitionRuntimeLikeCpp,
    PreparedPlayerSpellAcquisitionLikeCpp, PreparedPlayerSpellAcquisitionOutcomeLikeCpp,
    apply_prepared_player_spell_acquisition_actions_like_cpp,
    apply_prepared_player_spell_acquisition_with_before_actions_like_cpp,
    apply_prepared_player_spell_acquisition_with_fault_like_cpp,
    install_prepared_player_spell_acquisition_runtime_like_cpp,
    prepare_player_spell_acquisition_like_cpp,
};
use wow_persistence::{
    PlayerSpellAcquisitionDurableOperationLikeCpp,
    PlayerSpellAcquisitionMoneyReconciliationLikeCpp,
    PlayerSpellAcquisitionSkillRowLikeCpp as DurablePlayerSkillRowLikeCpp,
    PlayerSpellAcquisitionSpellRowLikeCpp as DurablePlayerSpellRowLikeCpp,
    classify_player_spell_acquisition_money_reconciliation_like_cpp,
};
use wow_spell_acquisition::test_fixtures::SpellAcquisitionPlanFixtureLikeCpp;
use wow_spell_acquisition::{
    PlannedAcquisitionMutationLikeCpp, PlannedSpellTransitionLikeCpp,
    PlayerAcquisitionLifecycleLikeCpp, PlayerSpellAcquisitionRowLikeCpp,
    PlayerSpellAcquisitionSnapshotLikeCpp, PlayerSpellPersistenceStateLikeCpp,
    SpellAcquisitionPlanLikeCpp, SpellAcquisitionPostCommitActionLikeCpp,
    SpellAcquisitionProvenanceLikeCpp, SpellAcquisitionPublicationRequirementLikeCpp,
    SpellAcquisitionRootLikeCpp,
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
        publication_requirements: vec![
            SpellAcquisitionPublicationRequirementLikeCpp::UpdateLearnOrKnowSpellCriteria {
                spell_id: 100,
            },
            SpellAcquisitionPublicationRequirementLikeCpp::LearnedSpell {
                spell_id: 100,
                favorite: false,
                suppress_messaging: false,
            },
            SpellAcquisitionPublicationRequirementLikeCpp::UpdateLearnSpellQuestObjective {
                spell_id: 100,
            },
        ],
        profession_association_inputs: Vec::new(),
        post_commit_actions: vec![
            SpellAcquisitionPostCommitActionLikeCpp::UpdateLearnOrKnowSpellCriteria {
                spell_id: 100,
            },
            SpellAcquisitionPostCommitActionLikeCpp::LearnedSpell {
                spell_id: 100,
                favorite: false,
                suppress_messaging: false,
            },
            SpellAcquisitionPostCommitActionLikeCpp::UpdateLearnSpellQuestObjective {
                spell_id: 100,
            },
        ],
        diagnostics: Vec::new(),
        resulting_snapshot: snapshot(vec![learned]),
    }
    .build();
    (source, plan)
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum FakeRuntimeEvent {
    Install,
    Begin,
    Record(SpellAcquisitionPostCommitActionLikeCpp),
    GrantDualWield,
    Publish(SpellAcquisitionPostCommitActionLikeCpp, Option<i32>),
}

#[derive(Default)]
struct FakeRuntime {
    character_guid: Option<wow_core::ObjectGuid>,
    canonical_player: bool,
    fail_install: bool,
    dual_wield_grants: usize,
    events: Vec<FakeRuntimeEvent>,
}

impl PlayerSpellAcquisitionRuntimeLikeCpp for FakeRuntime {
    fn character_guid(&self) -> Option<wow_core::ObjectGuid> {
        self.character_guid
    }
    fn has_canonical_player(&self) -> bool {
        self.canonical_player
    }
    fn install_snapshot(
        &mut self,
        _snapshot: &PlayerSpellAcquisitionSnapshotLikeCpp,
        _new_non_durable_skill_tombstone_ids: &BTreeSet<u16>,
    ) -> Result<(), PlayerSpellAcquisitionRuntimeApplyErrorLikeCpp> {
        if self.fail_install {
            return Err(PlayerSpellAcquisitionRuntimeApplyErrorLikeCpp::InvalidPreparedRuntime);
        }
        self.events.push(FakeRuntimeEvent::Install);
        Ok(())
    }
    fn begin_action_batch(&mut self) {
        self.events.push(FakeRuntimeEvent::Begin);
    }
    fn record_action(&mut self, action: SpellAcquisitionPostCommitActionLikeCpp) {
        self.events.push(FakeRuntimeEvent::Record(action));
    }
    fn grant_dual_wield(&mut self) -> bool {
        self.dual_wield_grants += 1;
        self.events.push(FakeRuntimeEvent::GrantDualWield);
        self.canonical_player
    }
    fn publish_action(
        &mut self,
        action: &SpellAcquisitionPostCommitActionLikeCpp,
        trait_definition_id: Option<i32>,
    ) {
        self.events.push(FakeRuntimeEvent::Publish(
            action.clone(),
            trait_definition_id,
        ));
    }
}

fn prepared_direct_learn_for_fake_runtime() -> PreparedPlayerSpellAcquisitionLikeCpp {
    let (source, plan) = direct_learn_plan();
    let PreparedPlayerSpellAcquisitionOutcomeLikeCpp::Ready(prepared) =
        prepare_player_spell_acquisition_like_cpp(&plan, &no_profession_changes(), &source)
            .expect("direct learn plan is valid")
    else {
        panic!("expected ready direct learn plan");
    };
    prepared
}

#[test]
fn combined_commit_reconciliation_requires_money_and_exact_durable_result() {
    use PlayerSpellAcquisitionMoneyReconciliationLikeCpp::{Committed, Indeterminate};

    assert_eq!(
        classify_player_spell_acquisition_money_reconciliation_like_cpp(80, 80, true, true),
        Committed
    );
    assert_eq!(
        classify_player_spell_acquisition_money_reconciliation_like_cpp(80, 100, false, true),
        Indeterminate,
        "the old balance cannot prove rollback after an ambiguous COMMIT"
    );
    assert_eq!(
        classify_player_spell_acquisition_money_reconciliation_like_cpp(80, 100, true, true),
        Indeterminate,
        "a later writer may restore money after the acquisition rows committed"
    );
    assert_eq!(
        classify_player_spell_acquisition_money_reconciliation_like_cpp(80, 80, false, true),
        Indeterminate,
        "money alone must never authorize publication of an incomplete acquisition"
    );
    assert_eq!(
        classify_player_spell_acquisition_money_reconciliation_like_cpp(100, 100, true, true),
        Committed,
        "a free trainer purchase is proven only by its complete durable result"
    );
    assert_eq!(
        classify_player_spell_acquisition_money_reconciliation_like_cpp(100, 100, false, true),
        Indeterminate,
        "an unchanged balance cannot prove rollback for a free purchase"
    );
    assert_eq!(
        classify_player_spell_acquisition_money_reconciliation_like_cpp(80, 80, true, false),
        Indeterminate,
        "an identical later operation must not authorize this attempt's publication"
    );
}

#[test]
fn every_durable_fault_boundary_discards_the_whole_operation_prefix() {
    #[derive(Clone, Debug, PartialEq, Eq)]
    struct DurableState {
        spells: Vec<DurablePlayerSpellRowLikeCpp>,
        favorites: Vec<i32>,
        skills: Vec<DurablePlayerSkillRowLikeCpp>,
    }

    fn execute_atomically(
        original: &DurableState,
        operations: &[PlayerSpellAcquisitionDurableOperationLikeCpp],
        fail_before_operation: Option<usize>,
        fail_before_commit: bool,
    ) -> DurableState {
        let mut transaction = original.clone();
        for (index, operation) in operations.iter().copied().enumerate() {
            if fail_before_operation == Some(index) {
                return original.clone();
            }
            match operation {
                PlayerSpellAcquisitionDurableOperationLikeCpp::LockCharacter => {}
                PlayerSpellAcquisitionDurableOperationLikeCpp::DeleteSpells => {
                    transaction.spells.clear()
                }
                PlayerSpellAcquisitionDurableOperationLikeCpp::DeleteFavoriteSpells => {
                    transaction.favorites.clear()
                }
                PlayerSpellAcquisitionDurableOperationLikeCpp::DeleteSkills => {
                    transaction.skills.clear()
                }
                PlayerSpellAcquisitionDurableOperationLikeCpp::InsertSpell(row) => {
                    transaction.spells.push(row)
                }
                PlayerSpellAcquisitionDurableOperationLikeCpp::InsertFavoriteSpell(id) => {
                    transaction.favorites.push(id)
                }
                PlayerSpellAcquisitionDurableOperationLikeCpp::InsertSkill(row) => {
                    transaction.skills.push(row)
                }
            }
        }
        if fail_before_commit {
            original.clone()
        } else {
            transaction
        }
    }

    let original = DurableState {
        spells: vec![DurablePlayerSpellRowLikeCpp {
            spell_id: 99,
            active: true,
            disabled: false,
        }],
        favorites: vec![99],
        skills: vec![DurablePlayerSkillRowLikeCpp {
            skill_id: 10,
            value: 1,
            maximum: 75,
            profession_slot: -1,
        }],
    };
    let operations = vec![
        PlayerSpellAcquisitionDurableOperationLikeCpp::LockCharacter,
        PlayerSpellAcquisitionDurableOperationLikeCpp::DeleteSpells,
        PlayerSpellAcquisitionDurableOperationLikeCpp::DeleteFavoriteSpells,
        PlayerSpellAcquisitionDurableOperationLikeCpp::DeleteSkills,
        PlayerSpellAcquisitionDurableOperationLikeCpp::InsertSpell(DurablePlayerSpellRowLikeCpp {
            spell_id: 100,
            active: true,
            disabled: false,
        }),
        PlayerSpellAcquisitionDurableOperationLikeCpp::InsertFavoriteSpell(100),
    ];

    for index in 0..operations.len() {
        assert_eq!(
            execute_atomically(&original, &operations, Some(index), false),
            original,
            "fault before operation {index} must roll back the entire prefix"
        );
    }
    assert_eq!(
        execute_atomically(&original, &operations, None, true),
        original,
        "fault at commit must not expose the transactional prefix"
    );
    assert_eq!(
        execute_atomically(&original, &operations, None, false),
        DurableState {
            spells: vec![DurablePlayerSpellRowLikeCpp {
                spell_id: 100,
                active: true,
                disabled: false,
            }],
            favorites: vec![100],
            skills: Vec::new(),
        }
    );
}

#[test]
fn trainer_fee_and_acquisition_share_every_rollback_boundary() {
    #[derive(Clone, Debug, PartialEq, Eq)]
    struct CombinedState {
        money: u64,
        spells: Vec<i32>,
        skills: Vec<u16>,
    }

    fn execute(original: &CombinedState, fail_before_step: Option<usize>) -> CombinedState {
        let mut transaction = original.clone();
        // Mirrors the combined transaction's destructive replacement,
        // deterministic inserts, guarded money update and COMMIT fence.
        let mut step = 0;
        macro_rules! transaction_step {
            ($body:expr) => {{
                if fail_before_step == Some(step) {
                    return original.clone();
                }
                $body;
                step += 1;
            }};
        }
        transaction_step!(transaction.spells.clear());
        transaction_step!(transaction.skills.clear());
        transaction_step!(transaction.spells.extend([200, 201]));
        transaction_step!(transaction.skills.push(164));
        transaction_step!(transaction.money = 80);
        if fail_before_step == Some(step) {
            return original.clone();
        }
        transaction
    }

    let original = CombinedState {
        money: 100,
        spells: vec![100],
        skills: vec![95],
    };
    for boundary in 0..=5 {
        assert_eq!(
            execute(&original, Some(boundary)),
            original,
            "fault boundary {boundary} must expose neither a fee nor an acquisition prefix"
        );
    }
    assert_eq!(
        execute(&original, None),
        CombinedState {
            money: 80,
            spells: vec![200, 201],
            skills: vec![164],
        }
    );
}

#[test]
fn generic_runtime_installs_before_ordered_record_and_publish() {
    let prepared = prepared_direct_learn_for_fake_runtime();
    let mut runtime = FakeRuntime {
        character_guid: prepared.character_guid,
        canonical_player: true,
        ..Default::default()
    };
    let before_actions_called = std::cell::Cell::new(false);

    apply_prepared_player_spell_acquisition_with_before_actions_like_cpp(
        &mut runtime,
        &prepared,
        |_| before_actions_called.set(true),
    )
    .expect("fake runtime accepts the prepared snapshot");

    assert!(before_actions_called.get());
    assert_eq!(
        runtime.events.len(),
        2 + prepared.post_commit_actions.len() * 2
    );
    assert_eq!(runtime.events[0], FakeRuntimeEvent::Install);
    assert_eq!(runtime.events[1], FakeRuntimeEvent::Begin);
    for (index, action) in prepared.post_commit_actions.iter().enumerate() {
        assert_eq!(
            runtime.events[index * 2 + 2],
            FakeRuntimeEvent::Record(action.clone())
        );
        assert_eq!(
            runtime.events[index * 2 + 3],
            FakeRuntimeEvent::Publish(action.clone(), None)
        );
    }
}

#[test]
fn generic_runtime_fault_stops_before_later_record_or_publication() {
    let prepared = prepared_direct_learn_for_fake_runtime();
    let mut runtime = FakeRuntime {
        character_guid: prepared.character_guid,
        canonical_player: true,
        ..Default::default()
    };

    assert_eq!(
        apply_prepared_player_spell_acquisition_with_fault_like_cpp(
            &mut runtime,
            &prepared,
            |point| {
                (point != PlayerSpellAcquisitionPublicationFaultPointLikeCpp::BeforeAction(1))
                    .then_some(())
                    .ok_or(())
            },
        ),
        Err(PlayerSpellAcquisitionRuntimeApplyErrorLikeCpp::PublicationInterrupted)
    );
    assert_eq!(runtime.events.len(), 4);
    assert!(matches!(runtime.events[0], FakeRuntimeEvent::Install));
    assert!(matches!(runtime.events[1], FakeRuntimeEvent::Begin));
    assert!(matches!(runtime.events[2], FakeRuntimeEvent::Record(_)));
    assert!(matches!(runtime.events[3], FakeRuntimeEvent::Publish(_, _)));
}

#[test]
fn generic_runtime_applies_dual_wield_once_across_deferred_publication() {
    let mut prepared = prepared_direct_learn_for_fake_runtime();
    prepared
        .post_commit_actions
        .push(SpellAcquisitionPostCommitActionLikeCpp::GrantDualWield {
            source_spell_id: 100,
            effect_record_id: 7,
            effect_index: 0,
        });
    let mut runtime = FakeRuntime {
        character_guid: prepared.character_guid,
        canonical_player: true,
        ..Default::default()
    };

    let actions =
        install_prepared_player_spell_acquisition_runtime_like_cpp(&mut runtime, &prepared)
            .expect("fake runtime installs before deferred publication");
    apply_prepared_player_spell_acquisition_actions_like_cpp(&mut runtime, &actions)
        .expect("deferred action publication succeeds");

    assert_eq!(runtime.dual_wield_grants, 1);
}
