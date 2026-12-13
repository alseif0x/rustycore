//! Creature scenarios for [`super`].
//!
//! Split out of character_tests.rs under #628; assertions and
//! registrations are unchanged and shared fixtures stay in the parent module.

use super::*;
use crate::handlers::test_support::session_shim_helpers_12 as s12;

#[tokio::test]
async fn quest_giver_status_tracked_supplied_creature_not_visible_sends_available_like_cpp() {
    let (mut session, send_rx) = make_quest_status_session();
    let mut store = store_with_quests(&[3001]);
    store.starter_quests.entry(9301).or_default().push(3001);
    session.set_quest_store(Arc::new(store));
    let guid = creature_guid(9301, 301);
    let mut manager = wow_map::MapManager::default();
    insert_creature(&mut manager, guid, 9301);
    attach_map_manager(&mut session, manager);
    assert!(!session.core.client_visible_guids_like_cpp.contains(&guid));

    s12::handle_quest_giver_status_tracked_query(&mut session, tracked_query_packet(&[guid])).await;

    assert_eq!(
        recv_status_multiple(&send_rx),
        vec![(guid, quest_giver_status::TRIVIAL)]
    );
}
#[tokio::test]
async fn creature_query_uses_typed_catalog_and_preserves_packet_projection_like_cpp() {
    let row = creature_query_catalog_row_like_cpp();
    let (mut session, send_rx) = make_session_with_send_capacity(1);
    install_world_query_catalogs_like_cpp(&mut session, [row.clone()], [], [], []);

    query_cx(&mut session)
        .handle_query_creature(QueryCreature { creature_id: 42 })
        .await;

    let mut names: [String; 4] = Default::default();
    names[0] = row.name;
    let expected = QueryCreatureResponse {
        creature_id: 42,
        allow: true,
        stats: Some(CreatureStats {
            title: row.subname,
            title_alt: row.title_alt,
            cursor_name: row.icon_name,
            civilian: row.civilian,
            leader: row.racial_leader,
            names,
            name_alts: Default::default(),
            flags: row.type_flags,
            creature_type: row.creature_type,
            creature_family: row.creature_family,
            classification: row.classification,
            proxy_creature_ids: row.kill_credits,
            display: CreatureDisplayStats {
                displays: vec![CreatureXDisplay {
                    creature_display_id: 19,
                    scale: 0.75,
                    probability: 0.25,
                }],
                total_probability: 0.25,
            },
            hp_multi: row.hp_multi,
            energy_multi: row.energy_multi,
            quest_items: Vec::new(),
            creature_movement_info_id: row.movement_id,
            health_scaling_expansion: 0,
            required_expansion: row.required_expansion,
            vignette_id: row.vignette_id,
            unit_class: row.unit_class,
            creature_difficulty_id: row.creature_difficulty_id,
            widget_set_id: row.widget_set_id,
            widget_set_unit_condition_id: row.widget_set_unit_condition_id,
        }),
    };
    assert_eq!(send_rx.try_recv().unwrap(), expected.to_bytes());
}
#[tokio::test]
async fn creature_query_repeats_response_like_cpp() {
    let row = creature_query_catalog_row_like_cpp();
    let (mut session, send_rx) = make_session_with_send_capacity(2);
    install_world_query_catalogs_like_cpp(&mut session, [row], [], [], []);

    query_cx(&mut session)
        .handle_query_creature(QueryCreature { creature_id: 42 })
        .await;
    query_cx(&mut session)
        .handle_query_creature(QueryCreature { creature_id: 42 })
        .await;

    assert!(send_rx.try_recv().is_ok());
    assert!(send_rx.try_recv().is_ok());
    assert!(send_rx.try_recv().is_err());
}
#[tokio::test]
async fn creature_query_missing_or_failed_catalog_emits_disallowed_response_like_cpp() {
    for with_empty_capability in [false, true] {
        let (mut session, send_rx) = make_session_with_send_capacity(1);
        if with_empty_capability {
            install_world_query_catalogs_like_cpp(&mut session, [], [], [], []);
        }

        query_cx(&mut session)
            .handle_query_creature(QueryCreature { creature_id: 43 })
            .await;

        assert_eq!(
            send_rx.try_recv().unwrap(),
            QueryCreatureResponse {
                creature_id: 43,
                allow: false,
                stats: None,
            }
            .to_bytes()
        );
    }
}
