//! Skill authority transitions execute under the generation-checked Player owner.
use super::*;
use crate::handlers::test_support::session_helpers::replace_complete_spell_acq_runtime;
use crate::handlers::test_support::session_helpers::{
    remove_current_player_from_map, with_owned_player, with_owned_player_mut,
};

#[test]
fn acquisition_install_matches_previous_validation_and_owner_state() {
    let (mut session, _, _) = make_session();
    install_canonical_player_owner_for_test(&mut session, 571, 0);
    for detached in [false, true] {
        if detached {
            assert!(remove_current_player_from_map(&mut session));
        }
        for variant in 0..20 {
            let spell = |id, state| RepresentedPlayerSpellLikeCpp {
                spell_id: id,
                state,
                active: true,
                disabled: false,
                favorite: true,
                dependent: true,
            };
            let mut spells = vec![
                spell(10, RepresentedPlayerSpellStateLikeCpp::New),
                spell(20, RepresentedPlayerSpellStateLikeCpp::Removed),
            ];
            let mut traits = vec![(10, 400)];
            let mut overrides = vec![(50, 10)];
            let skill = RepresentedPlayerSkillLikeCpp {
                skill_id: 333,
                step: 0,
                value: 0,
                max: 0,
                profession_slot: -1,
                state: RepresentedPlayerSkillStateLikeCpp::Deleted,
            };
            let mut skills = HashMap::from([(333, skill)]);
            let mut occupied = 1;
            let mut tombstones = BTreeSet::from([333]);
            match variant {
                1 => spells.push(spells[0]),
                2 => spells[0].spell_id = 0,
                3 => traits[0].1 = 0,
                4 => traits[0].0 = 20,
                5 => traits[0].0 = 30,
                6 => traits.push(traits[0]),
                7 => overrides[0].0 = 0,
                8 => {
                    skills.clear();
                    skills.insert(
                        0,
                        RepresentedPlayerSkillLikeCpp {
                            skill_id: 0,
                            ..skill
                        },
                    );
                }
                9 => {
                    skills.clear();
                    skills.insert(334, skill);
                }
                10 => skills.get_mut(&333).unwrap().value = 1,
                11 => occupied = 0,
                12 => occupied = 257,
                13 => {
                    tombstones.insert(999);
                }
                14 => skills.get_mut(&333).unwrap().state = RepresentedPlayerSkillStateLikeCpp::New,
                15 => overrides.push(overrides[0]),
                16 => spells[0].disabled = true,
                17 => spells[0].state = RepresentedPlayerSpellStateLikeCpp::Temporary,
                18 => {
                    spells.clear();
                    traits.clear();
                    overrides.clear();
                    skills.clear();
                    tombstones.clear();
                    occupied = 0;
                }
                19 => {
                    skills.get_mut(&333).unwrap().state =
                        RepresentedPlayerSkillStateLikeCpp::Unchanged
                }
                _ => {}
            }
            let prepare = |player: &mut Player| {
                let mut runtime = wow_entities::PlayerSpellRuntimeState::default();
                runtime.insert_fallback_row_like_cpp(
                    99,
                    wow_world_spell::canonical_player_spell_record_like_cpp(spell(
                        99,
                        RepresentedPlayerSpellStateLikeCpp::New,
                    )),
                );
                runtime.insert_trait_config_row_like_cpp(777, (1, 62, 4).into());
                runtime.mark_trait_authority_complete_like_cpp(true);
                player.replace_spell_runtime_like_cpp(runtime);
                player.replace_skill_records_like_cpp(
                    vec![],
                    false,
                    false,
                    Some(7),
                    BTreeSet::from([755]),
                );
                player.clear_data_changes();
            };
            let projection = |player: &Player| {
                (
                    player.spell_runtime_like_cpp().clone(),
                    player.skill_records_like_cpp().to_vec(),
                    player.skill_records_loaded_like_cpp(),
                    player.skill_records_complete_like_cpp(),
                    player.occupied_skill_slots_like_cpp(),
                    player.non_durable_skill_tombstones_like_cpp().clone(),
                    player.active_player_data_changes_mask().blocks().to_vec(),
                )
            };
            with_owned_player_mut(&session, prepare).unwrap();
            let expected_return = fixture_replace_spell_acq_runtime(
                &mut session,
                spells.clone(),
                traits.clone(),
                overrides.clone(),
                skills.clone(),
                occupied,
                tombstones.clone(),
            );
            let expected = with_owned_player(&session, projection);
            with_owned_player_mut(&session, prepare).unwrap();
            assert_eq!(
                replace_complete_spell_acq_runtime(
                    &mut session,
                    spells,
                    traits,
                    overrides,
                    skills,
                    occupied,
                    tombstones
                ),
                expected_return,
                "variant {variant}"
            );
            assert_eq!(
                with_owned_player(&session, projection),
                expected,
                "variant {variant}"
            );
        }
    }
}

#[test]
fn acquisition_install_rejects_stale_and_missing_owner_without_partial_replacement() {
    let (mut session, _, _) = make_session();
    let guid = install_canonical_player_owner_for_test(&mut session, 571, 0);
    let manager = Arc::clone(session.core.canonical_map_manager.as_ref().unwrap());
    assert!(remove_current_player_from_map(&mut session));
    let mut replacement = Box::new(Player::new(Some(1), false));
    replacement.unit_mut().world_mut().object_mut().create(guid);
    replacement.replace_skill_records_like_cpp(
        vec![],
        false,
        false,
        Some(7),
        BTreeSet::from([333]),
    );
    let handle = manager
        .lock()
        .unwrap()
        .install_detached_player_like_cpp(replacement)
        .unwrap();
    let projection = |player: &Player| {
        (
            player.spell_runtime_like_cpp().clone(),
            player.skill_records_loaded_like_cpp(),
            player.occupied_skill_slots_like_cpp(),
            player.non_durable_skill_tombstones_like_cpp().clone(),
        )
    };
    let expected = manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, projection);
    for missing in [false, true] {
        if missing {
            session.core.canonical_map_manager = None;
        }
        assert!(!replace_complete_spell_acq_runtime(
            &mut session,
            [],
            [],
            [],
            HashMap::new(),
            0,
            BTreeSet::new()
        ));
        assert_eq!(
            manager
                .lock()
                .unwrap()
                .with_player_like_cpp(handle, projection),
            expected
        );
    }
}

#[test]
fn skill_replacement_matches_previous_route_with_malformed_keys_and_tombstones() {
    let (mut session, _, _) = make_session();
    install_canonical_player_owner_for_test(&mut session, 571, 0);
    for detached in [false, true] {
        if detached {
            assert!(remove_current_player_from_map(&mut session));
        }
        for loaded in [false, true] {
            for complete in [false, true] {
                for variant in 0..7 {
                    let row = |id, state, value| RepresentedPlayerSkillLikeCpp {
                        skill_id: id,
                        step: 0,
                        value,
                        max: value,
                        profession_slot: -1,
                        state,
                    };
                    use RepresentedPlayerSkillStateLikeCpp as State;
                    let mut records = HashMap::from([
                        (333, row(333, State::Changed, 50)),
                        (755, row(755, State::Unchanged, 0)),
                        (999, row(999, State::Unchanged, 20)),
                        (164, row(164, State::New, 0)),
                    ]);
                    match variant {
                        1 => {
                            records.insert(333, row(333, State::Unchanged, 0));
                        }
                        2 => {
                            records.insert(333, row(333, State::Deleted, 0));
                        }
                        3 => {
                            records.insert(333, row(333, State::Deleted, 1));
                        }
                        4 => {
                            records.remove(&333);
                            records.insert(334, row(333, State::Deleted, 0));
                        }
                        5 => {
                            records.insert(334, row(333, State::Deleted, 0));
                        }
                        6 => {
                            records.insert(0, row(0, State::Unchanged, 0));
                        }
                        _ => {}
                    }
                    let prepare = |player: &mut Player| {
                        player.replace_skill_records_like_cpp(
                            vec![],
                            true,
                            true,
                            Some(7),
                            BTreeSet::from([333, 755, 999, 164, 1000]),
                        );
                        player.clear_data_changes();
                    };
                    let projection = |player: &Player| {
                        (
                            player.skill_records_like_cpp().to_vec(),
                            player.skill_records_loaded_like_cpp(),
                            player.skill_records_complete_like_cpp(),
                            player.occupied_skill_slots_like_cpp(),
                            player.non_durable_skill_tombstones_like_cpp().clone(),
                            player.active_player_data_changes_mask().blocks().to_vec(),
                        )
                    };
                    with_owned_player_mut(&session, prepare).unwrap();
                    let expected_return = crate::handlers::test_support::session_shim_helpers_11::fixture_replace_player_skill_records_like_cpp(&mut session, records.clone(),
                        loaded,
                        complete,);
                    let expected = with_owned_player(&session, projection);
                    with_owned_player_mut(&session, prepare).unwrap();
                    assert_eq!(
                        replace_skill_records(&mut session, records, loaded, complete),
                        expected_return
                    );
                    assert_eq!(with_owned_player(&session, projection), expected);
                }
            }
        }
    }
}

#[test]
fn skill_replacement_rejects_stale_and_missing_owner_without_replacing_tombstones() {
    let (mut session, _, _) = make_session();
    let guid = install_canonical_player_owner_for_test(&mut session, 571, 0);
    let manager = Arc::clone(session.core.canonical_map_manager.as_ref().unwrap());
    assert!(remove_current_player_from_map(&mut session));
    let mut replacement = Box::new(Player::new(Some(1), false));
    replacement.unit_mut().world_mut().object_mut().create(guid);
    replacement.replace_skill_records_like_cpp(
        vec![],
        false,
        false,
        Some(7),
        BTreeSet::from([333]),
    );
    let handle = manager
        .lock()
        .unwrap()
        .install_detached_player_like_cpp(replacement)
        .unwrap();
    for missing in [false, true] {
        if missing {
            session.core.canonical_map_manager = None;
        }
        assert!(!replace_skill_records(
            &mut session,
            HashMap::new(),
            true,
            true
        ));
        assert_eq!(
            manager
                .lock()
                .unwrap()
                .with_player_like_cpp(handle, |player| (
                    player.skill_records_loaded_like_cpp(),
                    player.occupied_skill_slots_like_cpp(),
                    player.non_durable_skill_tombstones_like_cpp().clone(),
                )),
            Some((false, Some(7), BTreeSet::from([333])))
        );
    }
}

#[test]
fn skill_lifecycle_finalization_matches_previous_route_on_active_and_detached_player() {
    let (mut session, _, _) = make_session();
    install_canonical_player_owner_for_test(&mut session, 571, 0);
    for detached in [false, true] {
        if detached {
            assert!(remove_current_player_from_map(&mut session));
        }
        for loaded in [false, true] {
            for complete in [false, true] {
                for occupied in [None, Some(0), Some(4)] {
                    for saved in [false, true] {
                        let prepare = |player: &mut Player| {
                            use wow_entities::{PlayerSkillLoadState as State, PlayerSkillRecord};
                            player.replace_skill_records_like_cpp(
                                [
                                    (333, State::New, 1),
                                    (755, State::Changed, 2),
                                    (333, State::Deleted, 3),
                                    (164, State::Unchanged, 4),
                                    (70000, State::Deleted, 5),
                                    (333, State::Changed, 6),
                                    (999, State::Deleted, 0),
                                ]
                                .into_iter()
                                .map(|(id, state, value)| PlayerSkillRecord {
                                    skill_line_id: id,
                                    current_value: value,
                                    max_value: value,
                                    step: 0,
                                    profession_slot: -1,
                                    state,
                                })
                                .collect(),
                                loaded,
                                complete,
                                occupied,
                                BTreeSet::from([333, 1000]),
                            );
                            player.clear_data_changes();
                        };
                        let projection = |player: &Player| {
                            (
                                player.skill_records_like_cpp().to_vec(),
                                player.skill_records_loaded_like_cpp(),
                                player.skill_records_complete_like_cpp(),
                                player.occupied_skill_slots_like_cpp(),
                                player.non_durable_skill_tombstones_like_cpp().clone(),
                                player.active_player_data_changes_mask().blocks().to_vec(),
                            )
                        };
                        with_owned_player_mut(&session, prepare).unwrap();
                        if saved {
                            s14::fixture_mark_player_skills_saved_like_cpp(&mut session);
                        } else {
                            clear_skill_tombstones(&mut session);
                        }
                        let expected = with_owned_player(&session, projection);
                        with_owned_player_mut(&session, prepare).unwrap();
                        if saved {
                            // An unrelated/absent committed group must not consume skill state.
                            let before = with_owned_player(&session, projection);
                            ssf::mark_current_player_save_to_db_committed_like_cpp(
                                &mut session,
                                &Default::default(),
                            );
                            assert_eq!(with_owned_player(&session, projection), before);
                            ssf::mark_current_player_save_to_db_committed_like_cpp(
                                &mut session,
                                &wow_persistence::PlayerCharacterCommittedGroupsLikeCpp {
                                    player_skills: true,
                                    ..Default::default()
                                },
                            );
                        } else {
                            session.clear_player_skill_tombstones_like_cpp();
                        }
                        assert_eq!(with_owned_player(&session, projection), expected);
                    }
                }
            }
        }
    }
}

#[test]
fn skill_lifecycle_finalization_rejects_stale_and_missing_owner() {
    let (mut session, _, _) = make_session();
    let guid = install_canonical_player_owner_for_test(&mut session, 571, 0);
    let manager = Arc::clone(session.core.canonical_map_manager.as_ref().unwrap());
    assert!(remove_current_player_from_map(&mut session));
    let mut replacement = Box::new(Player::new(Some(1), false));
    replacement.unit_mut().world_mut().object_mut().create(guid);
    replacement.replace_skill_records_like_cpp(
        vec![],
        false,
        false,
        Some(7),
        BTreeSet::from([333]),
    );
    let handle = manager
        .lock()
        .unwrap()
        .install_detached_player_like_cpp(replacement)
        .unwrap();
    for missing in [false, true] {
        if missing {
            session.core.canonical_map_manager = None;
        }
        session.clear_player_skill_tombstones_like_cpp();
        ssf::mark_current_player_save_to_db_committed_like_cpp(
            &mut session,
            &wow_persistence::PlayerCharacterCommittedGroupsLikeCpp {
                player_skills: true,
                ..Default::default()
            },
        );
        assert_eq!(
            manager
                .lock()
                .unwrap()
                .with_player_like_cpp(handle, |player| (
                    player.skill_records_loaded_like_cpp(),
                    player.occupied_skill_slots_like_cpp(),
                    player.non_durable_skill_tombstones_like_cpp().clone(),
                )),
            Some((false, Some(7), BTreeSet::from([333])))
        );
    }
}

#[test]
fn occupied_skill_slot_authority_matches_previous_route_for_active_and_detached_player() {
    let (mut session, _, _) = make_session();
    install_canonical_player_owner_for_test(&mut session, 571, 0);
    for detached in [false, true] {
        if detached {
            assert!(remove_current_player_from_map(&mut session));
        }
        for loaded in [false, true] {
            for complete in [false, true] {
                for ids in [
                    vec![],
                    vec![333],
                    vec![333, 333, 70000],
                    (1..=256).collect(),
                    (1..=257).collect(),
                ] {
                    for slots in [0, 1, 2, 256, 257] {
                        let prepare = |player: &mut Player| {
                            player.replace_skill_records_like_cpp(
                                ids.iter()
                                    .map(|id| wow_entities::PlayerSkillRecord {
                                        skill_line_id: *id,
                                        current_value: 0,
                                        max_value: 0,
                                        step: 0,
                                        profession_slot: -1,
                                        state: wow_entities::PlayerSkillLoadState::Deleted,
                                    })
                                    .collect(),
                                loaded,
                                complete,
                                Some(7),
                                BTreeSet::from([333]),
                            );
                        };
                        let projection = |player: &Player| {
                            (
                                player.skill_records_like_cpp().to_vec(),
                                player.skill_records_loaded_like_cpp(),
                                player.skill_records_complete_like_cpp(),
                                player.occupied_skill_slots_like_cpp(),
                                player.non_durable_skill_tombstones_like_cpp().clone(),
                            )
                        };
                        with_owned_player_mut(&session, prepare).unwrap();
                        let expected_return =
                            crate::handlers::test_support::session_shim_helpers_11::fixture_set_player_skill_occupied_slots_like_cpp(&mut session, slots);
                        let expected = with_owned_player(&session, projection);
                        with_owned_player_mut(&session, prepare).unwrap();
                        assert_eq!(
                            crate::handlers::test_support::session_shim_helpers_11::set_player_skill_occupied_slots_like_cpp(&mut session, slots),
                            expected_return
                        );
                        assert_eq!(with_owned_player(&session, projection), expected);
                    }
                }
            }
        }
    }
}

#[test]
fn occupied_skill_slot_authority_rejects_stale_and_missing_owner() {
    let (mut session, _, _) = make_session();
    let guid = install_canonical_player_owner_for_test(&mut session, 571, 0);
    let manager = Arc::clone(session.core.canonical_map_manager.as_ref().unwrap());
    assert!(remove_current_player_from_map(&mut session));
    let mut replacement = Box::new(Player::new(Some(1), false));
    replacement.unit_mut().world_mut().object_mut().create(guid);
    replacement.replace_skill_records_like_cpp(vec![], true, true, Some(7), BTreeSet::from([333]));
    let handle = manager
        .lock()
        .unwrap()
        .install_detached_player_like_cpp(replacement)
        .unwrap();
    for missing in [false, true] {
        if missing {
            session.core.canonical_map_manager = None;
        }
        assert!(!crate::handlers::test_support::session_shim_helpers_11::set_player_skill_occupied_slots_like_cpp(&mut session, 0));
        assert_eq!(
            manager
                .lock()
                .unwrap()
                .with_player_like_cpp(handle, |player| (
                    player.occupied_skill_slots_like_cpp(),
                    player.non_durable_skill_tombstones_like_cpp().clone()
                )),
            Some((Some(7), BTreeSet::from([333])))
        );
    }
}
