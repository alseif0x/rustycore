// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3

//! Unit tests for `achievements_runtime.rs` (`L18` / `#48`).

use super::super::wotlk_achievement_rules::*;
use super::*;

#[test]
fn criteria_progress_modes_match_cpp_semantics() {
    assert_eq!(
        compute_next_criteria_counter_like_cpp(10, 10, CriteriaProgressModeLikeCpp::Set),
        None
    );
    assert_eq!(
        compute_next_criteria_counter_like_cpp(10, 25, CriteriaProgressModeLikeCpp::Set),
        Some(25)
    );
    assert_eq!(
        compute_next_criteria_counter_like_cpp(10, 5, CriteriaProgressModeLikeCpp::Accumulate),
        Some(15)
    );
    assert_eq!(
        compute_next_criteria_counter_like_cpp(20, 10, CriteriaProgressModeLikeCpp::Highest),
        None
    );
    assert_eq!(
        compute_next_criteria_counter_like_cpp(20, 30, CriteriaProgressModeLikeCpp::Highest),
        Some(30)
    );
}

#[test]
fn builtin_wotlk_rules_cover_level_quests_hks_and_exalted() {
    let (crit_lvl, mode_lvl, lvl_rules) =
        builtin_wotlk_rules_for_criteria_type_like_cpp(CriteriaTypeLikeCpp::ReachLevel).unwrap();
    assert_eq!(crit_lvl, WOTLK_REACH_LEVEL_CRITERION_ID);
    assert_eq!(mode_lvl, CriteriaProgressModeLikeCpp::Highest);
    assert_eq!(lvl_rules.len(), 8);
    assert_eq!(lvl_rules.first().unwrap().achievement_id, 6);
    assert_eq!(lvl_rules.last().unwrap().achievement_id, 13);

    let (_, mode_hk, hk_rules) =
        builtin_wotlk_rules_for_criteria_type_like_cpp(CriteriaTypeLikeCpp::EarnHonorableKill)
            .unwrap();
    assert_eq!(mode_hk, CriteriaProgressModeLikeCpp::Accumulate);
    assert_eq!(hk_rules.first().unwrap().achievement_id, 238);
    assert_eq!(hk_rules.last().unwrap().required_count, 100_000);
}

#[test]
fn apply_criteria_progress_to_player_awards_milestones_without_duplicates() {
    let mut player = Player::new(None, false);
    let (crit_lvl, mode_lvl, lvl_rules) =
        builtin_wotlk_rules_for_criteria_type_like_cpp(CriteriaTypeLikeCpp::ReachLevel).unwrap();

    // Level 5 updates criteria progress to 5, earns no achievement yet.
    let (c1, e1) = apply_criteria_progress_to_player_like_cpp(
        &mut player,
        crit_lvl,
        5,
        mode_lvl,
        lvl_rules,
        1000,
    );
    assert_eq!(c1, Some(5));
    assert!(e1.is_empty());

    // Reaching Level 20 earns both Level 10 (6) and Level 20 (7).
    let (c2, e2) = apply_criteria_progress_to_player_like_cpp(
        &mut player,
        crit_lvl,
        20,
        mode_lvl,
        lvl_rules,
        2000,
    );
    assert_eq!(c2, Some(20));
    assert_eq!(e2, vec![6, 7]);

    // Re-evaluating Level 20 is idempotent (no duplicate awards or criteria delta).
    let (c3, e3) = apply_criteria_progress_to_player_like_cpp(
        &mut player,
        crit_lvl,
        20,
        mode_lvl,
        lvl_rules,
        3000,
    );
    assert_eq!(c3, None);
    assert!(e3.is_empty());

    // Accumulate 50 quests -> awards 50 Quests Completed (503).
    let (crit_q, mode_q, q_rules) =
        builtin_wotlk_rules_for_criteria_type_like_cpp(CriteriaTypeLikeCpp::CompleteQuestsCount)
            .unwrap();
    let (cq, eq) =
        apply_criteria_progress_to_player_like_cpp(&mut player, crit_q, 50, mode_q, q_rules, 4000);
    assert_eq!(cq, Some(50));
    assert_eq!(eq, vec![503]);
}

#[test]
fn honorable_kill_honor_and_gray_level_match_cpp_343() {
    assert_eq!(xp_gray_level_like_cpp(6), 0);
    assert_eq!(xp_gray_level_like_cpp(80), 70);
    assert!((hk_honor_at_level_f_like_cpp(80, 1.0) - 124.0).abs() < 0.01);
    // Level 80 killing level 80 solo = 124 honor.
    assert_eq!(
        calculate_honorable_kill_honor_like_cpp(80, 80, 1),
        Some(124)
    );
    // Level 80 killing level 70 (gray) = None.
    assert_eq!(calculate_honorable_kill_honor_like_cpp(80, 70, 1), None);
    // Level 80 killing level 80 in a 4-player group = 31 honor.
    assert_eq!(calculate_honorable_kill_honor_like_cpp(80, 80, 4), Some(31));
    // Level 80 vs 80 in 8-player group = 15.5 before truncation; +100% -> 31 (not 30), +25% -> 19 (not 18), negative clamped to 0 -> 15.
    assert_eq!(
        calculate_honorable_kill_honor_with_aura_pct_like_cpp(80, 80, 8, 100),
        Some(31)
    );
    assert_eq!(
        calculate_honorable_kill_honor_with_aura_pct_like_cpp(80, 80, 8, 25),
        Some(19)
    );
    assert_eq!(
        calculate_honorable_kill_honor_with_aura_pct_like_cpp(80, 80, 8, -30),
        Some(15)
    );
    assert_eq!(
        CriteriaTypeLikeCpp::from_u16(5),
        Some(CriteriaTypeLikeCpp::ReachLevel)
    );
    assert_eq!(
        CriteriaTypeLikeCpp::from_u16(165),
        Some(CriteriaTypeLikeCpp::DefeatDungeonEncounter)
    );
    assert_eq!(CriteriaTypeLikeCpp::from_u16(999), None);
}
