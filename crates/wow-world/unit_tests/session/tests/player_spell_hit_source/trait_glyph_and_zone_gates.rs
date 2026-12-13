use super::*;
use crate::handlers::test_support::session_helpers::load_rep_glyph_row;
use crate::handlers::test_support::session_helpers::player_world_local_state;

#[test]
fn player_spell_hit_source_authority_requires_empty_traits_and_active_glyphs_like_cpp() {
    let mut session = complete_empty_player_spell_hit_authority_fixture_like_cpp();
    assert!(session.can_authorize_empty_player_spell_hit_aura_source_like_cpp());

    begin_trait_load(&mut session);
    assert!(set_complete_spell_traits(&mut session, []));
    assert!(
        !session.can_authorize_empty_player_spell_hit_aura_source_like_cpp(),
        "trait config and entry queries must both be authoritative"
    );

    assert!(complete_trait_load(
        &mut session,
        [(1, 1, 71, 1), (2, 1, 72, 1)],
        true,
    ));
    assert!(set_complete_spell_traits(&mut session, []));
    assert!(
        !session.can_authorize_empty_player_spell_hit_aura_source_like_cpp(),
        "a missing C++ specialization config can be created with granted entries"
    );

    assert!(complete_trait_load(
        &mut session,
        [(1, 1, 71, 1), (2, 1, 72, 1), (3, 1, 73, 1)],
        false,
    ));
    assert!(set_complete_spell_traits(&mut session, []));
    assert!(
        !session.can_authorize_empty_player_spell_hit_aura_source_like_cpp(),
        "a nonempty persisted entry query is not the narrow empty-config proof"
    );

    assert!(complete_trait_load(
        &mut session,
        [(1, 1, 71, 1), (2, 1, 72, 1), (3, 1, 73, 1)],
        true,
    ));
    assert!(set_complete_spell_traits(&mut session, []));
    assert!(session.can_authorize_empty_player_spell_hit_aura_source_like_cpp());

    assert!(set_complete_spell_traits(&mut session, [(90_010, 70_010,)]));
    assert!(
        !session.can_authorize_empty_player_spell_hit_aura_source_like_cpp(),
        "C++ active traits can cast an unrepresented trait spell"
    );

    assert!(set_complete_spell_traits(&mut session, []));
    assert!(load_rep_glyph_row(
        &mut session,
        &glyph_catalog::catalog(123),
        0,
        0,
        123
    ));
    assert!(
        !session.can_authorize_empty_player_spell_hit_aura_source_like_cpp(),
        "C++ _LoadGlyphAuras casts every nonzero active-group glyph"
    );

    crate::session::hub_mut(&mut session).set_represented_active_talent_group_like_cpp(1);
    assert!(
        session.can_authorize_empty_player_spell_hit_aura_source_like_cpp(),
        "an inactive-group glyph is not cast by C++ _LoadGlyphAuras"
    );
    crate::session::hub_mut(&mut session).set_represented_active_talent_group_like_cpp(0);
    assert!(!session.can_authorize_empty_player_spell_hit_aura_source_like_cpp());
}

#[test]
fn player_spell_hit_source_authority_gates_update_zone_aura_producers_like_cpp() {
    let mut session = complete_empty_player_spell_hit_authority_fixture_like_cpp();
    assert_eq!(
        player_world_local_state(&session),
        Some(
            wow_entities::PlayerWorldLocalState::from_represented_parts_like_cpp(
                1, 12, true, false, None, 0, None,
            )
        )
    );
    assert_eq!(player_flags_value(&session), Some(0));
    assert!(!player_has_flag(
        &session,
        PLAYER_FLAGS_WAR_MODE_DESIRED_LIKE_CPP
    ));
    assert_eq!(
        (
            wow_world_spell::represented_spell_area_autocast_source_is_empty_like_cpp(&session),
            session.represented_war_mode_update_zone_aura_source_is_empty_like_cpp(),
            area_pvp_rule_aura_empty(&session),
            zone_script_aura_inert(&session),
        ),
        (true, true, true, true),
    );
    assert!(session.can_authorize_empty_player_spell_hit_aura_source_like_cpp());

    set_loaded_player_flags(&mut session, PLAYER_FLAGS_WAR_MODE_DESIRED_LIKE_CPP);
    assert!(
        !session.can_authorize_empty_player_spell_hit_aura_source_like_cpp(),
        "C++ UpdateWarModeAuras casts 282559 or 269083 when War Mode is desired"
    );

    set_loaded_player_flags(&mut session, 0);
    crate::session::hub_mut(&mut session).set_player_zone_area_like_cpp(4_197, 4_197);
    set_zone_area_auth_complete(&mut session, true);
    assert!(
        !session.can_authorize_empty_player_spell_hit_aura_source_like_cpp(),
        "BattlefieldWG adds control phase-shift auras on zone entry"
    );

    crate::session::hub_mut(&mut session).set_player_zone_area_like_cpp(3_518, 3_697);
    set_zone_area_auth_complete(&mut session, true);
    assert!(
        session.can_authorize_empty_player_spell_hit_aura_source_like_cpp(),
        "OutdoorPvPNA spell 33795 is audited as incoming SpellHitResult-inert aura type 79"
    );

    set_zone_area_auth_complete(&mut session, false);
    assert!(
        !session.can_authorize_empty_player_spell_hit_aura_source_like_cpp(),
        "an unverified zone cannot prove OutdoorPvP/Battlefield sources hit-inert"
    );
}
