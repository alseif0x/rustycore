//! Cross-step barrier retains live permits within deadline and evicts terminal/dead/expired ones.
use super::*;
use wow_world::session::mailbox::SessionPhaseClaimLikeCpp;

#[test]
fn unresolved_barrier_evicts_interrupted_dead_and_expired_permits() {
    let start = Instant::now();
    let interrupted = SessionPhasePermitLikeCpp::new_like_cpp();
    let live_running = SessionPhasePermitLikeCpp::new_like_cpp();
    let dead_running = SessionPhasePermitLikeCpp::new_like_cpp();
    let revoked = SessionPhasePermitLikeCpp::new_like_cpp();
    let refused = SessionPhasePermitLikeCpp::new_like_cpp();
    for permit in [&interrupted, &live_running, &dead_running] {
        assert_eq!(permit.claim_like_cpp(), SessionPhaseClaimLikeCpp::Claimed);
    }
    assert!(interrupted.interrupt_after_start_like_cpp());
    revoked.revoke_before_start_like_cpp();
    assert!(refused.refuse_before_start_like_cpp());
    let mut barrier = vec![
        (Arc::clone(&interrupted), start),
        (Arc::clone(&live_running), start),
        (dead_running, start),
        (revoked, start),
        (refused, start),
    ];
    retain_unresolved_phase_permits_like_cpp(&mut barrier, start);
    assert_eq!(barrier.len(), 1);
    assert!(Arc::ptr_eq(&barrier[0].0, &live_running));
    retain_unresolved_phase_permits_like_cpp(
        &mut barrier,
        start + UNRESOLVED_PHASE_PERMIT_MAX_HOLD_LIKE_CPP,
    );
    assert!(barrier.is_empty());
}
