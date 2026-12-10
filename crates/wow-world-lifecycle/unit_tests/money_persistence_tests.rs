// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Session-free money commit reconciliation and cancellation fence tests
//! migrated from `wow-world` under `#1441` T1.

use std::sync::Arc;

use crate::{
    AbsolutePlayerMoneyCommitReconciliationLikeCpp, PlayerMoneyCommitCancellationFenceLikeCpp,
    reconcile_absolute_player_money_commit_like_cpp,
};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;

#[test]
fn ambiguous_absolute_money_commit_requires_exact_changed_row_evidence_like_cpp() {
    assert_eq!(
        reconcile_absolute_player_money_commit_like_cpp(100, 75, Some(75)),
        AbsolutePlayerMoneyCommitReconciliationLikeCpp::Committed
    );
    assert_eq!(
        reconcile_absolute_player_money_commit_like_cpp(100, 75, Some(100)),
        AbsolutePlayerMoneyCommitReconciliationLikeCpp::RolledBack
    );
    assert_eq!(
        reconcile_absolute_player_money_commit_like_cpp(100, 75, Some(90)),
        AbsolutePlayerMoneyCommitReconciliationLikeCpp::Indeterminate
    );
    assert_eq!(
        reconcile_absolute_player_money_commit_like_cpp(100, 75, None),
        AbsolutePlayerMoneyCommitReconciliationLikeCpp::Indeterminate
    );
    assert_eq!(
        reconcile_absolute_player_money_commit_like_cpp(100, 100, Some(100)),
        AbsolutePlayerMoneyCommitReconciliationLikeCpp::Indeterminate,
        "an unchanged money row cannot prove whether bundled non-money statements committed"
    );
}

#[test]
fn cancelled_money_commit_fence_permanently_closes_admission_before_disconnect_save() {
    let tracker = Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default());
    {
        let _armed = PlayerMoneyCommitCancellationFenceLikeCpp::new(Arc::clone(&tracker));
    }

    assert!(tracker.is_indeterminate_like_cpp());
    assert!(tracker.begin_like_cpp().is_err());

    let safe_tracker = Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default());
    {
        let mut known_outcome =
            PlayerMoneyCommitCancellationFenceLikeCpp::new(Arc::clone(&safe_tracker));
        known_outcome.disarm_like_cpp();
    }
    assert!(!safe_tracker.is_indeterminate_like_cpp());
    assert!(safe_tracker.begin_like_cpp().is_ok());
}

#[test]
fn vendor_currency_unknown_commit_is_quarantined_without_money_evidence_like_cpp() {
    assert_eq!(
        reconcile_absolute_player_money_commit_like_cpp(100, 100, Some(100)),
        AbsolutePlayerMoneyCommitReconciliationLikeCpp::Indeterminate,
        "currency-only vendor transactions use equal money markers, so a lost COMMIT reply must require relog instead of guessing"
    );
}
