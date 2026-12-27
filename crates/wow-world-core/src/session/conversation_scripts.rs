// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.125 `ConversationScript` runtime hooks
//! (`ScriptMgr.h:915-935`, `Conversation.cpp:215, 243`, `MiscHandler.cpp:1162-1166`, `L7` / `#48`).
//!
//! **Lock discipline:** `ConversationScriptRegistryLikeCpp` clones matching handlers out of its
//! `RwLock` before invoking them and is NEVER held at the same time as `MapManager`.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, RwLock};

use wow_core::ObjectGuid;

/// C++ `ConversationScript` lifecycle event kinds (`ScriptMgr.h:924-935`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConversationScriptEventKindLikeCpp {
    /// `ScriptMgr::OnConversationCreate(Conversation*, Unit* creator)` (`Conversation.cpp:215`).
    Create,
    /// `ScriptMgr::OnConversationStart(Conversation*)` (`Conversation.cpp:243`).
    Start,
    /// `ScriptMgr::OnConversationLineStarted(Conversation*, uint32 lineId, Player* sender)`
    /// (`MiscHandler.cpp:1166`).
    LineStarted,
}

/// Immutable conversation lifecycle snapshot passed to named `ConversationScript` handlers
/// strictly outside `MapManager`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationScriptEventLikeCpp {
    pub kind: ConversationScriptEventKindLikeCpp,
    pub script_name: String,
    pub conversation_guid: ObjectGuid,
    pub conversation_id: u32,
    pub map_id: u16,
    pub instance_id: u32,
    pub actor_guid: Option<ObjectGuid>,
    pub line_id: Option<u32>,
}

/// Callback registered by `conversation_template.ScriptName`.
pub type ConversationScriptHandlerLikeCpp =
    Arc<dyn Fn(&ConversationScriptEventLikeCpp) + Send + Sync>;

/// Process-wide registry of named `ConversationScript` handlers (uses `RwLock`, avoiding
/// `inventory::` macro surfaces per `handler-contract-check`).
#[derive(Default)]
pub struct ConversationScriptRegistryLikeCpp {
    handlers: RwLock<HashMap<String, ConversationScriptHandlerLikeCpp>>,
    conversation_store: RwLock<Option<Arc<wow_data::ConversationDataStoreLikeCpp>>>,
}

static GLOBAL_CONVERSATION_SCRIPT_REGISTRY: LazyLock<ConversationScriptRegistryLikeCpp> =
    LazyLock::new(ConversationScriptRegistryLikeCpp::new);

/// Access the process-wide [`ConversationScriptRegistryLikeCpp`].
#[must_use]
pub fn global_conversation_script_registry_like_cpp() -> &'static ConversationScriptRegistryLikeCpp
{
    &GLOBAL_CONVERSATION_SCRIPT_REGISTRY
}

impl ConversationScriptRegistryLikeCpp {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Install the immutable process-wide `ConversationDataStoreLikeCpp` loaded at startup
    /// (`ObjectMgr` / `ConversationDataStore`) for spell-triggered conversation creation when a
    /// session does not carry an explicit per-session fixture override.
    pub fn set_conversation_store_like_cpp(
        &self,
        store: Option<Arc<wow_data::ConversationDataStoreLikeCpp>>,
    ) {
        if let Ok(mut guard) = self.conversation_store.write() {
            *guard = store;
        }
    }

    #[must_use]
    pub fn conversation_store_like_cpp(
        &self,
    ) -> Option<Arc<wow_data::ConversationDataStoreLikeCpp>> {
        self.conversation_store.read().ok().and_then(|g| g.clone())
    }

    pub fn register_handler_like_cpp(
        &self,
        script_name: impl Into<String>,
        handler: ConversationScriptHandlerLikeCpp,
    ) {
        let name = script_name.into();
        if name.is_empty() {
            return;
        }
        if let Ok(mut guard) = self.handlers.write() {
            guard.insert(name, handler);
        }
    }

    pub fn unregister_handler_like_cpp(&self, script_name: &str) {
        if let Ok(mut guard) = self.handlers.write() {
            guard.remove(script_name);
        }
    }

    /// Invoke the registered handler for `event.script_name`, if any, strictly outside locks.
    /// Returns `true` when a handler was found and invoked.
    pub fn dispatch_like_cpp(&self, event: &ConversationScriptEventLikeCpp) -> bool {
        if event.script_name.is_empty() {
            return false;
        }
        let handler = self
            .handlers
            .read()
            .ok()
            .and_then(|guard| guard.get(&event.script_name).cloned());
        if let Some(cb) = handler {
            cb(event);
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn conversation_script_registry_dispatches_named_lifecycle_events_and_unregisters() {
        let reg = ConversationScriptRegistryLikeCpp::new();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen_c = Arc::clone(&seen);
        reg.register_handler_like_cpp(
            "conv_test_script",
            Arc::new(move |ev| {
                seen_c
                    .lock()
                    .unwrap()
                    .push((ev.kind, ev.conversation_id, ev.line_id));
            }),
        );
        let guid = ObjectGuid::create_player(1, 500);
        assert!(reg.dispatch_like_cpp(&ConversationScriptEventLikeCpp {
            kind: ConversationScriptEventKindLikeCpp::Create,
            script_name: "conv_test_script".into(),
            conversation_guid: guid,
            conversation_id: 901,
            map_id: 0,
            instance_id: 0,
            actor_guid: Some(guid),
            line_id: None,
        }));
        assert!(reg.dispatch_like_cpp(&ConversationScriptEventLikeCpp {
            kind: ConversationScriptEventKindLikeCpp::LineStarted,
            script_name: "conv_test_script".into(),
            conversation_guid: guid,
            conversation_id: 901,
            map_id: 0,
            instance_id: 0,
            actor_guid: Some(guid),
            line_id: Some(77),
        }));
        assert!(!reg.dispatch_like_cpp(&ConversationScriptEventLikeCpp {
            kind: ConversationScriptEventKindLikeCpp::Start,
            script_name: "other_script".into(),
            conversation_guid: guid,
            conversation_id: 901,
            map_id: 0,
            instance_id: 0,
            actor_guid: None,
            line_id: None,
        }));
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                (ConversationScriptEventKindLikeCpp::Create, 901, None),
                (
                    ConversationScriptEventKindLikeCpp::LineStarted,
                    901,
                    Some(77)
                ),
            ]
        );
        reg.unregister_handler_like_cpp("conv_test_script");
        assert!(!reg.dispatch_like_cpp(&ConversationScriptEventLikeCpp {
            kind: ConversationScriptEventKindLikeCpp::Start,
            script_name: "conv_test_script".into(),
            conversation_guid: guid,
            conversation_id: 901,
            map_id: 0,
            instance_id: 0,
            actor_guid: None,
            line_id: None,
        }));
    }
}
