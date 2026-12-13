//! Session scenarios exercising the represented world-entity responsibility.
//!
//! Split out of `session_tests.rs` under #626. Focused creature-melee children
//! retain access to the shared parent session-test fixtures.

use super::*;
use crate::handlers::test_support::session_helpers::set_player_bg_type_id;

#[path = "scenarios_world_entities_28/creature_melee_admission.rs"]
mod creature_melee_admission;
#[path = "scenarios_world_entities_28/creature_melee_damage.rs"]
mod creature_melee_damage;

#[test]
fn gameobject_use_flagdrop_unknown_entry_keeps_delete_without_bg_click_like_cpp() {
    let (mut session, _pkt_tx, _send_rx) = make_session();
    let player_guid = ObjectGuid::create_player(1, 99);
    let gameobject_guid =
        ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 571, 0, 777, 27);
    set_player_bg_type_id(&mut session, BATTLEGROUND_WS_LIKE_CPP);

    assert!(
        wow_world_entities::use_represented_gameobject_flagdrop_like_cpp(
            &mut session,
            gameobject_guid,
            player_guid,
            1,
            wow_entities::FlagDropUseSource {
                event_id: 0,
                pickup_spell_id: 33,
                expire_duration_ms: 44,
            },
        )
    );
    assert_eq!(
        session
            .world_entities
            .represented_gameobject_use_effects_since_like_cpp(0),
        vec![
            RepresentedGameObjectUseEffect::RemoveStealthOrInvisibilityAuras {
                gameobject_guid,
                player_guid,
            },
            RepresentedGameObjectUseEffect::BattlegroundFlagDropClicked {
                gameobject_guid,
                player_guid,
                gameobject_entry: 1,
                click_target: BattlegroundFlagDropClickTarget::None,
                event_id: 0,
                pickup_spell_id: 33,
                expire_duration_ms: 44,
            },
            RepresentedGameObjectUseEffect::GameObjectDeleted { gameobject_guid },
        ]
    );
}
#[test]
fn gameobject_use_new_flag_records_pickup_request_like_cpp() {
    let (mut session, _pkt_tx, _send_rx) = make_session();
    let player_guid = ObjectGuid::create_player(1, 99);
    let gameobject_guid =
        ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 571, 0, 777, 36);

    assert!(
        wow_world_entities::use_represented_gameobject_new_flag_like_cpp(
            &mut session,
            gameobject_guid,
            player_guid,
            179_830,
            wow_entities::NewFlagUseSource {
                pickup_spell_id: 11,
                expire_duration_ms: 22,
                respawn_time_ms: 33,
                flag_drop_entry: 44,
                exclusive_category: -55,
                world_state_id: 66,
                return_on_defender_interact: true,
            },
        )
    );
    assert_eq!(
        session
            .world_entities
            .represented_gameobject_use_effects_since_like_cpp(0),
        vec![
            RepresentedGameObjectUseEffect::NewFlagPickupRequested {
                gameobject_guid,
                player_guid,
                pickup_spell_id: 11,
                expire_duration_ms: 22,
                respawn_time_ms: 33,
                flag_drop_entry: 44,
                exclusive_category: -55,
                world_state_id: 66,
                return_on_defender_interact: true,
            },
            RepresentedGameObjectUseEffect::OutdoorPvpCustomSpellRequested {
                gameobject_guid,
                player_guid,
                gameobject_entry: 179_830,
                spell_id: 11,
                go_type: wow_entities::GAMEOBJECT_TYPE_NEW_FLAG,
                spell_lookup_difficulty_id: 0,
                spell_info_missing: false,
            },
            RepresentedGameObjectUseEffect::GameObjectPostUseSpellCast {
                gameobject_guid,
                target_guid: player_guid,
                caster_guid: gameobject_guid,
                spell_id: 11,
                triggered: false,
                caster: RepresentedGameObjectSpellCaster::GameObject,
                spell_lookup_difficulty_id: 0,
            },
            RepresentedGameObjectUseEffect::NewFlagOwnerStateRequested {
                gameobject_guid,
                player_guid,
                state: RepresentedNewFlagStateRequest::Taken,
            },
        ]
    );
    let state = session
        .world_entities
        .represented_gameobject_use_state_like_cpp(gameobject_guid)
        .unwrap();
    assert_eq!(
        state.new_flag_state,
        Some(RepresentedNewFlagStateRequest::Taken)
    );
    assert_eq!(state.new_flag_carrier_guid, Some(player_guid));
    assert!(state.new_flag_taken_from_base_game_time_ms.is_some());
    assert!(state.new_flag_respawn_until.is_none());
}
#[test]
fn gameobject_use_new_flag_rejects_non_in_base_state_like_cpp() {
    let (mut session, _pkt_tx, _send_rx) = make_session();
    let player_guid = ObjectGuid::create_player(1, 99);
    let gameobject_guid =
        ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 571, 0, 777, 36);
    session
        .world_entities
        .ensure_represented_gameobject_use_state_like_cpp(gameobject_guid)
        .new_flag_state = Some(RepresentedNewFlagStateRequest::Taken);

    assert!(
        !wow_world_entities::use_represented_gameobject_new_flag_like_cpp(
            &mut session,
            gameobject_guid,
            player_guid,
            179_830,
            wow_entities::NewFlagUseSource {
                pickup_spell_id: 11,
                expire_duration_ms: 22,
                respawn_time_ms: 33,
                flag_drop_entry: 44,
                exclusive_category: -55,
                world_state_id: 66,
                return_on_defender_interact: true,
            },
        )
    );
    assert!(
        session
            .world_entities
            .represented_gameobject_use_effects_since_like_cpp(0)
            .is_empty()
    );
}
