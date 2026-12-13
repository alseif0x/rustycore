use super::*;
use crate::handlers::test_support::session_helpers::canonical_player_snapshot;
use crate::handlers::test_support::session_helpers::{bpet_unlock_slot, complete_bpet_slot_load};

#[test]
fn player_spell_hit_source_sync_sets_and_mutations_invalidate_canonical_auras_like_cpp() {
    let (mut session, _, _) = make_session();
    let player_guid = ObjectGuid::create_player(1, 70_013);
    let canonical = shared_canonical_map_manager();
    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player_guid,
        "AuthorityCanonical".into(),
        Position::ZERO,
        571,
        1,
        1,
        1,
        0,
    ));
    assert!(s12::install_detached_canonical_player_for_test_like_cpp(
        &mut session
    ));
    insert_session_player_into_canonical_map_like_cpp(&session, &canonical, 571, 0);
    wow_world_spell::set_player_aura_authority_complete_like_cpp(&mut session, true);
    complete_equip_inv_load(&mut session);
    assert!(set_complete_spell_rows(
        &mut session,
        std::iter::empty::<RepresentedPlayerSpellLikeCpp>(),
    ));
    complete_empty_player_dynamic_spell_hit_aura_sources_like_cpp(&mut session);

    assert_eq!(
        session.sync_player_spell_hit_aura_authority_to_canonical_like_cpp(),
        Some(true)
    );
    assert_eq!(
        canonical_player_snapshot(&session, |player| player
            .unit()
            .subsystems()
            .auras
            .has_complete_spell_hit_inert_aura_authority_like_cpp()),
        Some(true)
    );

    assert!(bpet_unlock_slot(&mut session, 0));
    assert_eq!(
        canonical_player_snapshot(&session, |player| player
            .unit()
            .subsystems()
            .auras
            .has_complete_spell_hit_inert_aura_authority_like_cpp()),
        Some(false),
        "battle-pet slot mutations must revoke the canonical proof immediately"
    );
    assert!(!session.can_authorize_empty_player_spell_hit_aura_source_like_cpp());
    assert!(complete_bpet_slot_load(
        &mut session,
        [(0, None, true), (1, None, true), (2, None, true),]
    ));
    assert_eq!(
        session.sync_player_spell_hit_aura_authority_to_canonical_like_cpp(),
        Some(true)
    );

    wow_world_spell::learn_known_spell_like_cpp(&mut session, 90_003);
    assert_eq!(
        canonical_player_snapshot(&session, |player| player
            .unit()
            .subsystems()
            .auras
            .has_complete_spell_hit_inert_aura_authority_like_cpp()),
        Some(false),
        "known-spell mutation must revoke the canonical proof immediately"
    );

    set_known_spells(&mut session, Vec::new());
    assert!(set_complete_spell_rows(
        &mut session,
        std::iter::empty::<RepresentedPlayerSpellLikeCpp>(),
    ));
    assert!(set_complete_spell_traits(&mut session, []));
    assert_eq!(
        session.sync_player_spell_hit_aura_authority_to_canonical_like_cpp(),
        Some(true)
    );
    begin_equip_inv_auth_load(&mut session);
    assert_eq!(
        canonical_player_snapshot(&session, |player| player
            .unit()
            .subsystems()
            .auras
            .has_complete_spell_hit_inert_aura_authority_like_cpp()),
        Some(false),
        "starting a new equipment query must revoke the canonical proof"
    );
}
