// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Process-wide function-pointer bridge allowing `wow-world-quest` to invoke
//! live C++ `SmartAI::OnQuestAccept` / `SmartAI::OnQuestReward` and
//! `SmartGameObjectAI::OnQuestAccept` / `SmartGameObjectAI::OnQuestReward`
//! owned by `wow-world-creature` without coupling `wow-world-quest` to
//! `wow-world-creature` or enlarging the `WorldSession` trait impl surface.

use std::sync::OnceLock;

use wow_core::ObjectGuid;

use super::SessionCore;

/// Signature of the process-installed quest SmartAI dispatcher (`reward_opt == None`
/// for `OnQuestAccept` / `SMART_EVENT_ACCEPTED_QUEST = 19`; `Some(opt)` for
/// `OnQuestReward` / `SMART_EVENT_REWARD_QUEST = 20`).
pub type QuestSmartAiDispatchHookLikeCpp = fn(&SessionCore, ObjectGuid, u32, Option<u32>);

static QUEST_SMART_AI_DISPATCH_HOOK: OnceLock<QuestSmartAiDispatchHookLikeCpp> = OnceLock::new();

/// Install the process-wide quest SmartAI dispatcher once at startup when
/// `wow-world-creature` registers its live `CreatureTextCatalogsLikeCpp`.
pub fn register_quest_smart_ai_dispatch_hook_like_cpp(hook: QuestSmartAiDispatchHookLikeCpp) {
    let _ = QUEST_SMART_AI_DISPATCH_HOOK.set(hook);
}

/// Dispatch live `OnQuestAccept` (`reward_opt == None`) or `OnQuestReward`
/// (`reward_opt == Some(opt)`) if the creature SmartAI dispatcher is registered.
pub fn dispatch_quest_smart_ai_hook_like_cpp(
    core: &SessionCore,
    quest_giver_guid: ObjectGuid,
    quest_id: u32,
    reward_opt: Option<u32>,
) {
    if let Some(hook) = QUEST_SMART_AI_DISPATCH_HOOK.get() {
        hook(core, quest_giver_guid, quest_id, reward_opt);
    }
}
