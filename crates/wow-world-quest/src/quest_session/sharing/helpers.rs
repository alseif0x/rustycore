// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Pure quest-sharing eligibility predicates and sender/receiver helper routines.

use super::*;

pub(super) fn represented_receiver_quest_reward_status_like_cpp(
    quest: &wow_data::quest::QuestTemplate,
    receiver: &wow_world_core::player_directory::PlayerQuestSharingSnapshot,
) -> bool {
    // C++ `Player::GetQuestRewardStatus(quest_id)` (`Player.cpp:15515-15530`):
    // non-repeatable seasonal quests check `m_seasonalquests`, non-repeatable
    // quests check `m_RewardedQuests`, and repeatable quests return `false`
    // (their `m_RewardedQuests` entry only gates repeat XP).
    if quest.is_seasonal_like_cpp() && !quest.is_repeatable() {
        return receiver
            .seasonal_quests
            .get(&quest.event_id_for_quest_like_cpp())
            .is_some_and(|bucket| bucket.contains(&quest.id));
    }
    if !quest.is_repeatable() {
        return receiver.rewarded_quests.contains(&quest.id);
    }
    false
}

pub(super) fn evaluate_post_reputation_push_rejection_like_cpp(
    quest_store: &wow_data::quest::QuestStore,
    quest: &wow_data::quest::QuestTemplate,
    receiver: &wow_world_core::player_directory::PlayerQuestSharingSnapshot,
    disable_mgr: Option<&wow_data::DisableMgrLikeCpp>,
) -> Option<(u8, u8, RepresentedPushQuestToPartyOutcomeReasonLikeCpp)> {
    // C++ `Player::SatisfyQuestDependentQuests(quest, false)` preserves this
    // sub-gate order: PreviousQuest, DependentPreviousQuests,
    // BreadcrumbQuest, DependentBreadcrumbQuests. Expansion, CanTakeQuest,
    // success fanout, SetQuestSharingInfo, details, and auto-accept stay
    // deliberately unsupported after these represented prerequisites.
    let previous_quest_prerequisite_failed = if quest.prev_quest_id > 0 {
        !receiver
            .rewarded_quests
            .contains(&quest.prev_quest_id.unsigned_abs())
    } else if quest.prev_quest_id < 0 {
        receiver
            .active_quest_statuses
            .get(&quest.prev_quest_id.unsigned_abs())
            .copied()
            != Some(QUEST_STATUS_INCOMPLETE_LIKE_CPP)
    } else {
        false
    };

    let mut prerequisite_failure_reason = previous_quest_prerequisite_failed.then_some(
        RepresentedPushQuestToPartyOutcomeReasonLikeCpp::ReceiverSatisfyQuestPreviousQuestPrerequisite,
    );

    if prerequisite_failure_reason.is_none()
        && represented_satisfy_quest_dependent_previous_quests_failed_like_cpp(
            quest_store,
            quest,
            &receiver.rewarded_quests,
        )
    {
        prerequisite_failure_reason = Some(
            RepresentedPushQuestToPartyOutcomeReasonLikeCpp::ReceiverSatisfyQuestDependentPreviousQuestsPrerequisite,
        );
    }

    if prerequisite_failure_reason.is_none() && quest.breadcrumb_for_quest_id != 0 {
        let mut visited = std::collections::HashSet::new();
        visited.insert(quest.id);
        if represented_satisfy_quest_breadcrumb_quest_failed_like_cpp(
            quest_store,
            quest,
            receiver,
            disable_mgr,
            &mut visited,
        ) {
            prerequisite_failure_reason = Some(
                RepresentedPushQuestToPartyOutcomeReasonLikeCpp::ReceiverSatisfyQuestBreadcrumbQuestPrerequisite,
            );
        }
    }

    if prerequisite_failure_reason.is_none()
        && represented_satisfy_quest_dependent_breadcrumb_quests_failed_like_cpp(
            quest,
            &receiver.active_quest_statuses,
        )
    {
        prerequisite_failure_reason = Some(
            RepresentedPushQuestToPartyOutcomeReasonLikeCpp::ReceiverSatisfyQuestDependentBreadcrumbQuestsPrerequisite,
        );
    }

    if let Some(reason) = prerequisite_failure_reason {
        return Some((
            QUEST_PUSH_REASON_PREREQUISITE_LIKE_CPP,
            QUEST_PUSH_REASON_PREREQUISITE_TO_RECIPIENT_LIKE_CPP,
            reason,
        ));
    }

    if i32::from(receiver.active_expansion) < quest.expansion {
        return Some((
            QUEST_PUSH_REASON_EXPANSION_LIKE_CPP,
            QUEST_PUSH_REASON_EXPANSION_TO_RECIPIENT_LIKE_CPP,
            RepresentedPushQuestToPartyOutcomeReasonLikeCpp::ReceiverSatisfyQuestExpansionRequiredExpansion,
        ));
    }

    if !represented_can_take_quest_after_expansion_like_cpp(
        quest_store,
        quest,
        receiver,
        disable_mgr,
    ) {
        return Some((
            QUEST_PUSH_REASON_INVALID_LIKE_CPP,
            QUEST_PUSH_REASON_INVALID_TO_RECIPIENT_LIKE_CPP,
            RepresentedPushQuestToPartyOutcomeReasonLikeCpp::ReceiverCanTakeQuestInvalid,
        ));
    }

    None
}

pub(super) fn represented_can_share_quest_like_cpp<H: QuestHandlerSessionHostLikeCpp>(
    host: &H,
    quest: &wow_data::quest::QuestTemplate,
) -> bool {
    quest.flags & QUEST_FLAGS_SHARABLE_LIKE_CPP != 0
        && crate::represented_player_quest_status_like_cpp(host, quest.id)
            .is_some_and(|status| status.is_some())
}

pub(super) fn send_push_quest_result_to_sender_if_available_like_cpp<
    H: QuestHandlerSessionHostLikeCpp,
>(
    host: &H,
    sender_guid: Option<ObjectGuid>,
    result: u8,
) {
    if let Some(sender_guid) = sender_guid {
        host.send_packet(&QuestPushResultResponse {
            sender_guid,
            result,
            quest_title: String::new(),
        });
    }
}

pub(super) fn send_push_quest_result_to_sender_with_title_if_available_like_cpp<
    H: QuestHandlerSessionHostLikeCpp,
>(
    host: &H,
    sender_guid: ObjectGuid,
    result: u8,
    quest_title: String,
) {
    host.send_packet(&QuestPushResultResponse {
        sender_guid,
        result,
        quest_title,
    });
}

pub(super) fn player_race_or_class_mask_like_cpp(id: u8) -> u32 {
    if id == 0 {
        return 0;
    }

    1_u32
        .checked_shl(u32::from(id.saturating_sub(1)))
        .unwrap_or(0)
}

fn represented_satisfy_quest_dependent_previous_quests_failed_like_cpp(
    quest_store: &wow_data::quest::QuestStore,
    quest: &wow_data::quest::QuestTemplate,
    receiver_rewarded_quests: &std::collections::HashSet<u32>,
) -> bool {
    crate::QuestEligibilityCx::represented_satisfy_quest_dependent_previous_quests_failed_like_cpp(
        quest_store,
        quest,
        receiver_rewarded_quests,
    )
}

fn represented_satisfy_quest_dependent_breadcrumb_quests_failed_like_cpp(
    quest: &wow_data::quest::QuestTemplate,
    receiver_active_quest_statuses: &std::collections::HashMap<u32, u8>,
) -> bool {
    crate::QuestEligibilityCx::represented_satisfy_quest_dependent_breadcrumb_quests_failed_like_cpp(
        quest,
        receiver_active_quest_statuses,
    )
}

/// Recursive C++ `Player::SatisfyQuestBreadcrumbQuest` (`Player.cpp:15173-15195`)
/// evaluated against a party-push receiver's `PlayerQuestSharingSnapshot`.
fn represented_satisfy_quest_breadcrumb_quest_failed_like_cpp(
    quest_store: &wow_data::quest::QuestStore,
    quest: &wow_data::quest::QuestTemplate,
    receiver: &wow_world_core::player_directory::PlayerQuestSharingSnapshot,
    disable_mgr: Option<&wow_data::DisableMgrLikeCpp>,
    visited: &mut std::collections::HashSet<u32>,
) -> bool {
    if quest.breadcrumb_for_quest_id == 0 {
        return false;
    }
    let target_id = quest.breadcrumb_for_quest_id.unsigned_abs();
    if !visited.insert(target_id) {
        return true;
    }
    let Some(target) = quest_store.get(target_id) else {
        return true;
    };
    if !represented_can_take_quest_after_expansion_like_cpp(
        quest_store,
        target,
        receiver,
        disable_mgr,
    ) {
        return true;
    }
    if target.is_df_quest_like_cpp() && receiver.df_quests.contains(&target.id) {
        return true;
    }
    if !target.is_df_quest_like_cpp()
        && target.is_daily_like_cpp()
        && receiver.daily_quests_completed.contains(&target.id)
    {
        return true;
    }
    if !target.is_available_for(receiver.race, receiver.class, receiver.level) {
        return true;
    }
    if i32::from(receiver.active_expansion) < target.expansion {
        return true;
    }
    if target.prev_quest_id > 0 {
        if !receiver
            .rewarded_quests
            .contains(&target.prev_quest_id.unsigned_abs())
        {
            return true;
        }
    } else if target.prev_quest_id < 0 {
        if receiver
            .active_quest_statuses
            .get(&target.prev_quest_id.unsigned_abs())
            .copied()
            != Some(QUEST_STATUS_INCOMPLETE_LIKE_CPP)
        {
            return true;
        }
    }
    if represented_satisfy_quest_dependent_previous_quests_failed_like_cpp(
        quest_store,
        target,
        &receiver.rewarded_quests,
    ) {
        return true;
    }
    if represented_satisfy_quest_dependent_breadcrumb_quests_failed_like_cpp(
        target,
        &receiver.active_quest_statuses,
    ) {
        return true;
    }
    if target.breadcrumb_for_quest_id != 0
        && represented_satisfy_quest_breadcrumb_quest_failed_like_cpp(
            quest_store,
            target,
            receiver,
            disable_mgr,
            visited,
        )
    {
        return true;
    }
    false
}

fn represented_can_take_quest_after_expansion_like_cpp(
    quest_store: &wow_data::quest::QuestStore,
    quest: &wow_data::quest::QuestTemplate,
    receiver: &wow_world_core::player_directory::PlayerQuestSharingSnapshot,
    disable_mgr: Option<&wow_data::DisableMgrLikeCpp>,
) -> bool {
    // C++ anchor: `Player::CanTakeQuest`, Player.cpp:14087-14097, after the
    // push handler has already emitted dedicated messages for class/race/level,
    // reputation, prerequisite, daily/DF, and expansion gates. Evaluates
    // DisableMgr, SatisfyQuestStatus, SatisfyQuestTimed, SatisfyQuestSkill,
    // SatisfyQuestWeek/Month/Seasonal, and SatisfyQuestExclusiveGroup (including
    // peer weekly/seasonal checks per Player.cpp:15360).
    if disable_mgr.is_some_and(|mgr| {
        mgr.is_disabled_for_like_cpp(wow_data::DISABLE_TYPE_QUEST, quest.id, None, 0, None)
    }) {
        return false;
    }

    let receiver_status = receiver
        .active_quest_statuses
        .get(&quest.id)
        .copied()
        .unwrap_or(QUEST_STATUS_NONE_LIKE_CPP);
    if receiver_status != QUEST_STATUS_NONE_LIKE_CPP {
        return false;
    }
    if !quest.is_repeatable() && receiver.rewarded_quests.contains(&quest.id) {
        return false;
    }

    if quest.limit_time_secs > 0 && receiver.has_active_timed_quest {
        return false;
    }

    if quest.required_skill_id != 0
        && let Ok(skill_id) = u16::try_from(quest.required_skill_id)
        && !receiver
            .skill_values
            .get(&skill_id)
            .is_some_and(|&value| u32::from(value) >= quest.required_skill_points)
    {
        return false;
    }

    if quest.is_weekly_like_cpp() && receiver.weekly_quests_completed.contains(&quest.id) {
        return false;
    }
    if quest.is_monthly_like_cpp() && receiver.monthly_quests_completed.contains(&quest.id) {
        return false;
    }
    if quest.is_seasonal_like_cpp()
        && receiver
            .seasonal_quests
            .get(&quest.event_id_for_quest_like_cpp())
            .is_some_and(|bucket| bucket.contains(&quest.id))
    {
        return false;
    }

    if quest.exclusive_group <= 0 {
        return true;
    }

    for peer_quest in quest_store
        .quests
        .values()
        .filter(|candidate| candidate.exclusive_group == quest.exclusive_group)
    {
        if peer_quest.id == quest.id {
            continue;
        }

        if peer_quest.is_df_quest_like_cpp() && receiver.df_quests.contains(&peer_quest.id) {
            return false;
        }
        if peer_quest.is_daily_like_cpp()
            && receiver.daily_quests_completed.contains(&peer_quest.id)
        {
            return false;
        }
        if peer_quest.is_weekly_like_cpp()
            && receiver.weekly_quests_completed.contains(&peer_quest.id)
        {
            return false;
        }
        if peer_quest.is_seasonal_like_cpp()
            && receiver
                .seasonal_quests
                .get(&peer_quest.event_id_for_quest_like_cpp())
                .is_some_and(|bucket| bucket.contains(&peer_quest.id))
        {
            return false;
        }

        if receiver
            .active_quest_statuses
            .get(&peer_quest.id)
            .copied()
            .unwrap_or(QUEST_STATUS_NONE_LIKE_CPP)
            != QUEST_STATUS_NONE_LIKE_CPP
        {
            return false;
        }

        if !(quest.is_repeatable() && peer_quest.is_repeatable())
            && receiver.rewarded_quests.contains(&peer_quest.id)
        {
            return false;
        }
    }

    true
}

pub fn send_repeatable_turn_in_request_items_like_cpp<H: QuestHandlerSessionHostLikeCpp>(
    host: &mut H,
    sender_guid: ObjectGuid,
    quest: &wow_data::quest::QuestTemplate,
) {
    let can_complete =
        crate::can_complete_repeatable_quest_represented_bounded_like_cpp(host, quest);
    if can_complete && !crate::represented_quest_has_item_objective_like_cpp(quest) {
        crate::send_represented_quest_giver_offer_reward_like_cpp(host, sender_guid, quest, true);
        return;
    }

    crate::send_represented_quest_giver_request_items_with_completion_like_cpp(
        host,
        sender_guid,
        quest,
        can_complete,
        true,
    );
}
