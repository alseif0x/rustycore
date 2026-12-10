//! Social handler registration & persistence-boundary regressions.

use super::*;

#[test]
fn del_ignore_dispatch_metadata_matches_cpp() {
    let entry = crate::session::registry::registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == ClientOpcodes::DelIgnore)
        .expect("DelIgnore handler entry");

    assert_eq!(entry.status, SessionStatus::LoggedIn);
    assert_eq!(entry.processing, PacketProcessing::ThreadUnsafe);
    assert_eq!(entry.handler_name, "handle_del_ignore");
}

#[test]
fn social_handler_source_cannot_reacquire_concrete_persistence() {
    let source = include_str!("../../../../src/handlers/social.rs")
        .split("#[cfg(test)]")
        .next()
        .expect("production source prefix");
    for forbidden in [
        "sqlx::",
        "CharacterDatabase",
        "CharStatements",
        ".pool()",
        "self.char_db()",
        "SELECT ",
        "INSERT INTO character_social",
        "UPDATE character_social",
        "DELETE FROM character_social",
    ] {
        assert!(
            !source.contains(forbidden),
            "social handler reacquired concrete persistence syntax: {forbidden}"
        );
    }
}
