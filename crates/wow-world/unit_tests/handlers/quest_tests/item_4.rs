//! Item and quest scenarios for [`super`] (split from quest_tests.rs under #628).

use super::*;

#[test]
fn quest_log_remove_inventory_registration_and_dispatcher_contract_like_cpp() {
    let entry = crate::session::registry::registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == ClientOpcodes::QuestLogRemoveQuest)
        .expect("QuestLogRemoveQuest handler registration");

    assert_eq!(entry.status, SessionStatus::LoggedIn);
    assert_eq!(entry.processing, PacketProcessing::Inplace);
    assert_eq!(entry.handler_name, "handle_quest_log_remove_quest");
    assert!(
        QUEST_HANDLER_REGISTRATIONS.contains(".handle_quest_log_remove_quest(pkt)"),
        "the QuestLogRemoveQuest registration must carry the call itself"
    );
}

#[tokio::test]
async fn quest_giver_choose_reward_records_reward_mail_sender_entry_like_cpp() {
    let (mut session, _send_rx) = make_session();
    let player_guid = session.player_guid().unwrap();
    let quest_id = 7026;
    let mut quest = quest_template(quest_id);
    quest.flags = QUEST_FLAGS_AUTO_COMPLETE_LIKE_CPP;
    quest.reward_mail_template_id = 55;
    quest.reward_mail_delay_secs = 900;
    quest.reward_mail_sender_entry = 1234;
    session.set_quest_store(Arc::new(QuestStore::from_quests_like_cpp([quest])));
    session
        .quest_state
        .fixture_insert_player_quest_status_like_cpp(
            quest_id,
            PlayerQuestStatus {
                quest_id,
                status: QUEST_STATUS_COMPLETE_LIKE_CPP,
                explored: false,
                accept_time_secs: 0,
                end_time_secs: 0,
                objective_counts: Vec::new(),
                slot: 0,
            },
        );

    qg_choose_reward_pkt(
        &mut session,
        player_guid,
        quest_id,
        QUEST_CHOICE_LOOT_ITEM_TYPE_ITEM_LIKE_CPP,
        0,
    )
    .await;

    assert_eq!(
        rep_quest_reward_mails(&session),
        &[RepresentedQuestRewardMailLikeCpp {
            quest_id,
            mail_template_id: 55,
            delay_secs: 900,
            sender_entry: Some(1234),
            quest_giver_guid: None,
            mail_template_lookup_unrepresented: true,
            mail_draft_runtime_unrepresented: true,
            character_db_transaction_unrepresented: true,
        }]
    );
}

/// Records each `player.quest_accepted` with the status saves already
/// requested and whether the canonical map lock was free.
pub(super) struct AcceptProbe {
    map: Option<crate::session::SharedCanonicalMapManager>,
    pub(super) saves:
        Arc<std::sync::Mutex<Vec<wow_persistence::PlayerQuestStatusPersistenceRequestLikeCpp>>>,
    pub(super) calls: std::sync::Mutex<Vec<(u32, u8, usize, bool)>>,
}

impl wow_module_api::PlayerModule for AcceptProbe {
    fn on_quest_accepted(
        &self,
        snapshot: &wow_module_api::QuestAcceptedSnapshot,
        effects: &mut wow_module_api::ScopedEffects<'_>,
    ) {
        self.calls.lock().unwrap().push((
            snapshot.quest_id,
            snapshot.slot,
            self.saves.lock().unwrap().len(),
            self.map.as_ref().is_none_or(|map| map.try_lock().is_ok()),
        ));
        effects.send_system_message_self("Accepted!");
    }
}

/// Install a quest status port answering `outcome` and a probe module.
pub(super) fn install_accept_probe(
    session: &mut WorldSession,
    outcome: wow_persistence::PersistenceOutcomeLikeCpp,
) -> Arc<AcceptProbe> {
    let fixture = PlayerQuestPersistencePortFixtureLikeCpp {
        outcome,
        ..Default::default()
    };
    let saves = Arc::clone(&fixture.status_requests);
    set_player_quest_port(session, Arc::new(fixture));
    let probe = Arc::new(AcceptProbe {
        map: session.core.canonical_map_manager.clone(),
        saves,
        calls: std::sync::Mutex::new(Vec::new()),
    });
    let mut registry = wow_module_api::ModuleRegistry::new();
    registry
        .register_module(
            wow_module_api::ModuleDescriptor::new(
                "alpha.accept",
                wow_module_api::ModuleVersion {
                    major: 1,
                    minor: 0,
                    patch: 0,
                },
                "Accept",
            )
            .unwrap(),
            wow_module_api::ModuleHooks::new().player(Arc::clone(&probe) as _),
        )
        .unwrap();
    session.install_module_hooks_like_cpp(Arc::new(registry));
    probe
}

/// A quest giver offering `quest_id` from a gameobject on the canonical map.
fn quest_giver_session(
    quest_id: u32,
    entry: u32,
    low: u32,
) -> (WorldSession, flume::Receiver<Vec<u8>>, ObjectGuid) {
    let (mut session, send_rx) = make_session();
    let source_guid = gameobject_guid(entry, i64::from(low));
    let quest = quest_template(quest_id);
    let mut store = QuestStore::from_quests_like_cpp([quest]);
    assert!(store.insert_gameobject_starter_relation_like_cpp(entry, quest_id));
    session.set_quest_store(Arc::new(store));
    let mut manager = wow_map::MapManager::default();
    insert_gameobject(&mut manager, source_guid, entry);
    insert_player_with_reputation(&mut manager, session.player_guid().unwrap(), 0, 0);
    {
        let player = manager
            .find_map_mut(571, 0)
            .expect("quest giver fixture map")
            .map_mut()
            .get_typed_player_mut(session.player_guid().unwrap())
            .expect("quest giver fixture Player");
        player.set_race_class_gender(1, 1, wow_constants::Gender::Male);
        player.unit_mut().set_level(80);
        player.unit_mut().set_max_health(100);
        player.unit_mut().set_health(100);
    }
    attach_map_manager(&mut session, manager);
    assert!(s12::adopt_player(&mut session));
    record_go_questgiver(
        &mut session,
        571,
        source_guid,
        entry,
        Position::new(10.0, 0.0, 0.0, 0.0),
    );
    (session, send_rx, source_guid)
}

/// `player.quest_accepted` (#1444 H1): AzerothCore `OnPlayerQuestAccept`
/// (`PlayerQuest.cpp:426`). Once, after the status save applied, with no map
/// guard held, before the gossip is closed (C++ SendCloseGossip).
#[tokio::test]
async fn quest_giver_accept_raises_the_quest_accepted_hook_once_like_cpp() {
    let quest_id = 7202;
    let (mut session, send_rx, source_guid) = quest_giver_session(quest_id, 9302, 302);
    let probe = install_accept_probe(
        &mut session,
        wow_persistence::PersistenceOutcomeLikeCpp::Applied { rows: 1 },
    );
    let _ = publish_quest_log_map_values_like_cpp(&mut session);
    let _ = send_rx.try_iter().count();
    let (realm_tx, realm_rx) = flume::bounded::<Vec<u8>>(8);
    install_session_realm_send_channel(&mut session, realm_tx);

    qg_accept_quest(
        &mut session,
        quest_giver_cmsg_packet(source_guid, quest_id, 0x00),
    )
    .await;

    assert_eq!(*probe.calls.lock().unwrap(), vec![(quest_id, 0, 1, true)]);
    assert_eq!(publish_quest_log_map_values_like_cpp(&mut session), 1);
    let opcodes: Vec<_> = send_rx
        .try_iter()
        .map(|bytes| wow_packet::WorldPacket::from_bytes(&bytes).server_opcode())
        .collect();
    assert_eq!(
        opcodes,
        vec![Some(wow_constants::ServerOpcodes::UpdateObject)],
        "Instance channel carries UpdateObject only; no QUEST_GIVER_QUEST_COMPLETE on accept"
    );
    assert_eq!(
        realm_rx
            .try_iter()
            .map(|bytes| wow_packet::WorldPacket::from_bytes(&bytes).server_opcode())
            .collect::<Vec<_>>(),
        vec![
            Some(wow_constants::ServerOpcodes::Chat),
            Some(wow_constants::ServerOpcodes::GossipComplete),
        ],
        "C++ Opcodes.cpp routes both SMSG_CHAT (system message) and SMSG_GOSSIP_COMPLETE on CONNECTION_TYPE_REALM in order"
    );
}

/// A failed or unknown status save is not a durable accept: no hook
/// (#1444 review F1).
#[tokio::test]
async fn an_unsaved_quest_accept_raises_no_hook_like_cpp() {
    for (low, outcome) in [
        (
            303,
            wow_persistence::PersistenceOutcomeLikeCpp::Failed {
                reason: "rolled back".to_owned(),
            },
        ),
        (
            304,
            wow_persistence::PersistenceOutcomeLikeCpp::Unknown {
                reason: "commit reply lost".to_owned(),
            },
        ),
    ] {
        let quest_id = 7200 + low;
        let (mut session, _send_rx, source_guid) = quest_giver_session(quest_id, 9300 + low, low);
        let probe = install_accept_probe(&mut session, outcome);
        qg_accept_quest(
            &mut session,
            quest_giver_cmsg_packet(source_guid, quest_id, 0x00),
        )
        .await;
        assert_eq!(
            probe.saves.lock().unwrap().len(),
            1,
            "the accept tried to save"
        );
        assert!(probe.calls.lock().unwrap().is_empty());
    }
}
