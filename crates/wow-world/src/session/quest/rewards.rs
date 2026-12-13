//! Represented quest completion, turn-in and reward choice.
//!
//! Moved out of the Session root under #605. Behaviour is preserved; the
//! canonical owner of this state is unchanged.

use super::*;

impl WorldSession {
    pub fn set_game_event_quest_complete_sender_like_cpp(
        &mut self,
        sender: flume::Sender<GameEventQuestCompleteCommandLikeCpp>,
    ) {
        self.core.directory.game_event_quest_complete_tx = Some(sender);
    }
    /// Set the QuestFactionReward store used by C++ quest reputation reward lookup.
    pub fn set_quest_faction_reward_store(&mut self, store: Arc<QuestFactionRewardStore>) {
        self.catalogs.quests.faction_reward_store = Some(store);
    }
    /// Set the QuestMoneyReward store (loaded from QuestMoneyReward.db2).
    pub fn set_quest_money_reward_store(&mut self, store: Arc<QuestMoneyRewardStore>) {
        self.catalogs.quests.money_reward_store = Some(store);
    }
}
