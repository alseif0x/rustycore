// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Pre-validation GM `.command` / `!command` chat hook matching C++
//! `WorldSession::HandleMessagechatOpcode` (`ChatHandler.cpp:212-236`).

use wow_chat::command_parser::is_gm_command_candidate_like_cpp;
use wow_handler::HandlerFuture;
use wow_packet::ClientPacket;
use wow_packet::WorldPacket;
use wow_packet::packets::chat::{
    ChatMessage, ChatMessageChannel, ChatMessageEmote, ChatMessageWhisper,
};
use wow_world_core::session::connection_identity::unix_now;

use super::{ChatHandlerHostLikeCpp, LANG_UNIVERSAL_LIKE_CPP, is_known_language_like_cpp};

/// Catalog-side hook executing C++ `ChatHandler(this).ParseCommands(msg.c_str())`
/// (`ChatHandler.cpp:234`) without adding any associated item to `WorldSession`.
pub trait GmCommandDispatchCatalogLikeCpp<S: ?Sized> {
    fn try_execute_gm_command_like_cpp<'a>(
        &'a self,
        _session: &'a mut S,
        _text: &'a str,
    ) -> HandlerFuture<'a, bool> {
        Box::pin(async { false })
    }
}

/// Blanket supertrait on `ChatHandlerHostLikeCpp<C>` that elaborates
/// `C: GmCommandDispatchCatalogLikeCpp<S>` through `Self` so the direct
/// `register_chat_handlers_like_cpp<S, C>` registrar keeps its frozen signature
/// and `WorldSession` gains zero associated items.
pub trait ChatHandlerGmHostProofLikeCpp<C> {
    fn dispatch_gm_command_through_catalog_like_cpp<'a>(
        &'a mut self,
        catalogs: &'a C,
        text: &'a str,
    ) -> HandlerFuture<'a, bool>;
}

impl<S, C> ChatHandlerGmHostProofLikeCpp<C> for S
where
    C: GmCommandDispatchCatalogLikeCpp<S>,
{
    fn dispatch_gm_command_through_catalog_like_cpp<'a>(
        &'a mut self,
        catalogs: &'a C,
        text: &'a str,
    ) -> HandlerFuture<'a, bool> {
        catalogs.try_execute_gm_command_like_cpp(self, text)
    }
}

/// Return `true` only when the session passes C++ `ChatHandler.cpp:200-233`
/// pre-command admission without emitting side effects (so unauthorized or
/// rejected messages fall through cleanly to the normal chat handler).
fn precheck_gm_command_chat_admission_like_cpp<S, C>(
    session: &mut S,
    catalogs: &C,
    language: Option<i32>,
    allow_while_gm_silenced: bool,
    text: &str,
) -> bool
where
    S: ChatHandlerHostLikeCpp<C>,
{
    if text.is_empty() || text.len() > 511 || !is_gm_command_candidate_like_cpp(text) {
        return false;
    }
    if let Some(lang) = language
        && (lang == LANG_UNIVERSAL_LIKE_CPP || !is_known_language_like_cpp(lang))
    {
        return false;
    }
    let cx = session.chat_handler_cx_like_cpp(catalogs);
    if cx.hub.shared().core.account_state.mute_time_like_cpp > unix_now() {
        return false;
    }
    if !allow_while_gm_silenced && cx.has_gm_silence_aura_like_cpp() {
        return false;
    }
    true
}

pub(super) async fn try_dispatch_gm_command_from_chat_like_cpp<S, C>(
    session: &mut S,
    catalogs: &C,
    pkt: &WorldPacket,
) -> bool
where
    S: ChatHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    let mut copy = pkt.clone();
    let Ok(msg) = ChatMessage::read(&mut copy) else {
        return false;
    };
    if !precheck_gm_command_chat_admission_like_cpp(
        session,
        catalogs,
        Some(msg.language),
        false,
        &msg.text,
    ) {
        return false;
    }
    session
        .dispatch_gm_command_through_catalog_like_cpp(catalogs, &msg.text)
        .await
}

pub(super) async fn try_dispatch_gm_command_from_channel_like_cpp<S, C>(
    session: &mut S,
    catalogs: &C,
    pkt: &WorldPacket,
) -> bool
where
    S: ChatHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    let mut copy = pkt.clone();
    let Ok(msg) = ChatMessageChannel::read(&mut copy) else {
        return false;
    };
    if !precheck_gm_command_chat_admission_like_cpp(
        session,
        catalogs,
        Some(msg.language),
        false,
        &msg.text,
    ) {
        return false;
    }
    session
        .dispatch_gm_command_through_catalog_like_cpp(catalogs, &msg.text)
        .await
}

pub(super) async fn try_dispatch_gm_command_from_whisper_like_cpp<S, C>(
    session: &mut S,
    catalogs: &C,
    pkt: &WorldPacket,
) -> bool
where
    S: ChatHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    let mut copy = pkt.clone();
    let Ok(msg) = ChatMessageWhisper::read(&mut copy) else {
        return false;
    };
    if !precheck_gm_command_chat_admission_like_cpp(
        session,
        catalogs,
        Some(msg.language),
        true,
        &msg.text,
    ) {
        return false;
    }
    session
        .dispatch_gm_command_through_catalog_like_cpp(catalogs, &msg.text)
        .await
}

pub(super) async fn try_dispatch_gm_command_from_emote_like_cpp<S, C>(
    session: &mut S,
    catalogs: &C,
    pkt: &WorldPacket,
) -> bool
where
    S: ChatHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    let mut copy = pkt.clone();
    let Ok(msg) = ChatMessageEmote::read(&mut copy) else {
        return false;
    };
    if !precheck_gm_command_chat_admission_like_cpp(session, catalogs, None, false, &msg.text) {
        return false;
    }
    session
        .dispatch_gm_command_through_catalog_like_cpp(catalogs, &msg.text)
        .await
}
