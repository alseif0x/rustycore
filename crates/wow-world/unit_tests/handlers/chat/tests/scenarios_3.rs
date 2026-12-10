//! Chat session-command World-composition regression test. Single-session
//! addon chat tests live in `wow-world-social/unit_tests/chat_tests/`.

use super::*;

#[tokio::test]
async fn addon_command_delivers_only_when_prefix_registered_like_cpp() {
    let receiver = ObjectGuid::create_player(1, 501);
    let (mut session, _, send_rx) = session_for_chat_routing_like_cpp(receiver);
    session.set_state(crate::session::SessionState::LoggedIn);
    session
        .social
        .set_addon_filter_for_test_like_cpp(vec!["ABC".to_string()], true);
    let packet = ChatPkt {
        msg_type: ChatMsg::Raid,
        language: LANG_ADDON_LIKE_CPP,
        sender_guid: ObjectGuid::create_player(1, 502),
        sender_name: "Sender".to_string(),
        target_guid: ObjectGuid::EMPTY,
        target_name: String::new(),
        prefix: "ABC".to_string(),
        channel: String::new(),
        text: "payload".to_string(),
        virtual_realm: 0,
    };

    session
        .session_command_tx()
        .try_send(SessionCommand::SendAddonIfRegisteredLikeCpp(
            SendAddonIfRegisteredLikeCppCommand {
                prefix: "XYZ".to_string(),
                packet_bytes: packet.to_bytes(),
            },
        ))
        .expect("command queued");
    session
        .process_represented_session_commands_like_cpp()
        .await;
    assert!(send_rx.try_recv().is_err());

    let packet = ChatPkt {
        prefix: "ABC".to_string(),
        ..packet
    };
    session
        .session_command_tx()
        .try_send(SessionCommand::SendAddonIfRegisteredLikeCpp(
            SendAddonIfRegisteredLikeCppCommand {
                prefix: "ABC".to_string(),
                packet_bytes: packet.to_bytes(),
            },
        ))
        .expect("command queued");
    session
        .process_represented_session_commands_like_cpp()
        .await;
    let delivered = send_rx.try_recv().expect("registered prefix delivered");
    assert_eq!(chat_slash_cmd(&delivered), ChatMsg::Raid as u8);
    assert_eq!(chat_language(&delivered), LANG_ADDON_LIKE_CPP);
}
