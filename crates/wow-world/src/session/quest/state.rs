//! Represented quest log state at the Session boundary.
//!
//! Moved out of the Session root under #605. Behaviour is preserved; the
//! canonical owner of this state is unchanged.

use super::*;

impl WorldSession {
    /// Install the narrow loaded policy used by SetQuestStatus and `_SaveQuestStatus`.
    pub fn set_quest_status_save_policy_like_cpp(
        &mut self,
        ignore_auto_complete: bool,
        keep_abandoned: Option<bool>,
    ) {
        self.config.quest_ignore_auto_complete_like_cpp = ignore_auto_complete;
        self.config.quest_status_keep_abandoned_like_cpp = keep_abandoned;
    }

    /// Set C++ `CONFIG_QUEST_IGNORE_RAID` for objective progress admission.
    pub fn set_quest_ignore_raid_like_cpp(&mut self, ignore: bool) {
        self.config.quest_ignore_raid_like_cpp = ignore;
    }

    /// Set C++ `CONFIG_QUEST_ENABLE_QUEST_TRACKER` for quest completion.
    pub fn set_quest_enable_quest_tracker_like_cpp(&mut self, enabled: bool) {
        self.config.quest_enable_quest_tracker_like_cpp = enabled;
    }

    /// Set the quest store shared reference.
    pub fn set_quest_store(&mut self, store: Arc<wow_data::quest::QuestStore>) {
        self.core
            .invalidate_canonical_player_spell_hit_aura_authority_like_cpp();
        self.catalogs.quests.store = Some(store);
    }
    /// Set the QuestV2 store shared reference used for C++ quest unique-bit lookups.
    pub fn set_quest_v2_store(&mut self, store: Arc<QuestV2Store>) {
        self.catalogs.quests.v2_store = Some(store);
    }
    /// Set the QuestInfo store used by C++ Quest::GetQuestTag/IsImportant.
    pub fn set_quest_info_store(&mut self, store: Arc<QuestInfoStore>) {
        self.catalogs.quests.info_store = Some(store);
    }
    /// Set C++ `CONFIG_QUEST_LOW_LEVEL_HIDE_DIFF`.
    pub fn set_quest_low_level_hide_diff_like_cpp(&mut self, value: u32) {
        self.quest_state
            .set_quest_low_level_hide_diff_like_cpp(value);
    }
    /// Set C++ `CONFIG_QUEST_HIGH_LEVEL_HIDE_DIFF`.
    pub fn set_quest_high_level_hide_diff_like_cpp(&mut self, value: u32) {
        self.quest_state
            .set_quest_high_level_hide_diff_like_cpp(value);
    }
    /// Set the QuestXP store (loaded from QuestXP.db2).
    pub fn set_quest_xp_store(&mut self, store: Arc<wow_data::quest_xp::QuestXpStore>) {
        self.catalogs.quests.xp_store = Some(store);
    }
    pub fn set_min_quest_scaled_xp_ratio_like_cpp(&mut self, ratio: u32) {
        self.quest_state
            .set_min_quest_scaled_xp_ratio_like_cpp(ratio);
    }
    #[cfg_attr(not(test), allow(unused_variables))]
    pub(crate) fn record_represented_adventure_map_start_quest_like_cpp(
        &mut self,
        request: RepresentedAdventureMapStartQuestLikeCpp,
    ) {
        #[cfg(test)]
        self.instances
            .record_represented_adventure_map_start_quest_for_test_like_cpp(request);
    }
}
