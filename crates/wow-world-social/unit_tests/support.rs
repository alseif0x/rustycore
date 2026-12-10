// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Minimal per-domain test host for `#1441` T2 (`wow-world-social` pilot).

use std::sync::Arc;

use crate::{
    ArenaTeamHandlerCxLikeCpp, CalendarHandlerCxLikeCpp, ChatHandlerCxLikeCpp,
    ChatModuleHookPortLikeCpp, GuildBankHandlerCxLikeCpp, GuildHandlerCxLikeCpp,
    ReputationHandlerCxLikeCpp, SessionSocialLimits, SocialContactsHandlerCxLikeCpp,
    TradeHandlerCxLikeCpp, mutate_player_guild_state_for_test_like_cpp,
};
use wow_persistence::SocialPersistencePortLikeCpp;
use wow_world_core::session::state::{SessionFixtures, SessionWorldConfig};
use wow_world_core::session::{
    ChatPolicyCatalogsLikeCpp, HubMut, HubRef, SessionCatalogs, SessionCore,
};
use wow_world_entities::WorldEntitiesState;
use wow_world_inventory::InventoryState;
use wow_world_spell::SessionSpellState;

pub(crate) struct NoopChatModuleHooks;
impl ChatModuleHookPortLikeCpp for NoopChatModuleHooks {}
static NOOP_CHAT_MODULE_HOOKS: NoopChatModuleHooks = NoopChatModuleHooks;

pub(crate) struct SocialTestHost {
    pub core: SessionCore,
    pub catalogs: SessionCatalogs,
    pub config: SessionWorldConfig,
    pub fixtures: SessionFixtures,
    pub social: SessionSocialLimits,
    pub inventory: InventoryState,
    pub spell_state: SessionSpellState,
    pub world_entities: WorldEntitiesState,
    pub social_persistence: Option<Arc<dyn SocialPersistencePortLikeCpp>>,
}

impl SocialTestHost {
    pub(crate) fn new() -> (Self, flume::Receiver<Vec<u8>>) {
        let (_pkt_tx, pkt_rx) = flume::bounded(8);
        let (send_tx, send_rx) = flume::unbounded();
        let (cmd_tx, cmd_rx) = flume::bounded(8);
        let conn = wow_session::SessionConnection::new(send_tx, pkt_rx);
        let core = SessionCore::new_for_world_session_like_cpp(
            1,
            "SocialPilotTest".into(),
            0,
            2,
            2,
            54_261,
            "enUS".into(),
            cmd_tx,
            cmd_rx,
            conn,
            vec![0; 40],
        );
        let host = Self {
            core,
            catalogs: SessionCatalogs::default(),
            config: SessionWorldConfig::default(),
            fixtures: SessionFixtures::default(),
            social: SessionSocialLimits::default(),
            inventory: InventoryState::new_like_cpp(),
            spell_state: SessionSpellState::new_like_cpp(),
            world_entities: WorldEntitiesState::new_like_cpp(),
            social_persistence: None,
        };
        (host, send_rx)
    }

    pub(crate) fn hub_ref(&self) -> HubRef<'_> {
        HubRef {
            core: &self.core,
            catalogs: &self.catalogs,
            config: &self.config,
            fixtures: &self.fixtures,
        }
    }

    pub(crate) fn hub_mut(&mut self) -> HubMut<'_> {
        HubMut {
            core: &mut self.core,
            catalogs: &mut self.catalogs,
            config: &mut self.config,
            fixtures: &mut self.fixtures,
        }
    }

    pub(crate) fn set_guild_id(&mut self, guild_id: u64) {
        let hub = HubRef {
            core: &self.core,
            catalogs: &self.catalogs,
            config: &self.config,
            fixtures: &self.fixtures,
        };
        mutate_player_guild_state_for_test_like_cpp(&hub, &mut self.social, |s| {
            s.guild_id = (guild_id != 0).then_some(guild_id);
            s.authority_complete = true;
        });
    }

    pub(crate) fn set_guild_id_invited(&mut self, invited_guild_id: u64) {
        let hub = HubRef {
            core: &self.core,
            catalogs: &self.catalogs,
            config: &self.config,
            fixtures: &self.fixtures,
        };
        mutate_player_guild_state_for_test_like_cpp(&hub, &mut self.social, |s| {
            s.invited_guild_id = (invited_guild_id != 0).then_some(invited_guild_id);
        });
    }

    pub(crate) fn calendar_cx(&mut self) -> CalendarHandlerCxLikeCpp<'_> {
        let hub = HubMut {
            core: &mut self.core,
            catalogs: &mut self.catalogs,
            config: &mut self.config,
            fixtures: &mut self.fixtures,
        };
        CalendarHandlerCxLikeCpp::new(hub, &mut self.social)
    }

    pub(crate) fn reputation_cx(&mut self) -> ReputationHandlerCxLikeCpp<'_> {
        let factions = self.catalogs.factions.store.clone();
        let friendship = self.catalogs.friendship_rep_reaction_store.clone();
        ReputationHandlerCxLikeCpp::new(self.hub_mut(), factions, friendship)
    }

    pub(crate) fn trade_cx(&mut self) -> TradeHandlerCxLikeCpp<'_> {
        let hub = HubMut {
            core: &mut self.core,
            catalogs: &mut self.catalogs,
            config: &mut self.config,
            fixtures: &mut self.fixtures,
        };
        TradeHandlerCxLikeCpp::new(
            hub,
            &mut self.social,
            &mut self.inventory,
            &mut self.spell_state,
        )
    }

    pub(crate) fn guild_cx(&mut self) -> GuildHandlerCxLikeCpp<'_> {
        let hub = HubMut {
            core: &mut self.core,
            catalogs: &mut self.catalogs,
            config: &mut self.config,
            fixtures: &mut self.fixtures,
        };
        GuildHandlerCxLikeCpp::new(&mut self.social, hub)
    }

    pub(crate) fn guild_bank_cx(&mut self) -> GuildBankHandlerCxLikeCpp<'_> {
        let hub = HubMut {
            core: &mut self.core,
            catalogs: &mut self.catalogs,
            config: &mut self.config,
            fixtures: &mut self.fixtures,
        };
        GuildBankHandlerCxLikeCpp::new(
            hub,
            &mut self.inventory,
            &self.social,
            &self.world_entities,
            true,
        )
    }

    pub(crate) fn social_contacts_cx(&mut self) -> SocialContactsHandlerCxLikeCpp<'_> {
        let persistence = self.social_persistence.clone();
        SocialContactsHandlerCxLikeCpp::new(self.hub_mut(), persistence)
    }

    pub(crate) fn arena_team_cx(&mut self) -> ArenaTeamHandlerCxLikeCpp<'_> {
        let hub = HubMut {
            core: &mut self.core,
            catalogs: &mut self.catalogs,
            config: &mut self.config,
            fixtures: &mut self.fixtures,
        };
        ArenaTeamHandlerCxLikeCpp::new(hub, &mut self.social)
    }

    pub(crate) fn chat_policy(&self) -> ChatPolicyCatalogsLikeCpp {
        ChatPolicyCatalogsLikeCpp {
            addon_channel: self.config.addon_channel_like_cpp,
            fake_message_preventing: self.config.chat_fake_message_preventing_like_cpp,
            strict_link_checking_kick: self.config.chat_strict_link_checking_kick_like_cpp,
            level_requirements: self.config.chat_level_requirements_like_cpp,
            listen_ranges: self.config.chat_listen_ranges_like_cpp,
            flood: self.config.chat_flood_config_like_cpp,
            party_raid_warnings: self.config.party_raid_warnings_like_cpp,
        }
    }

    pub(crate) fn chat_cx_with_policy<'a>(
        &'a mut self,
        policy: &'a ChatPolicyCatalogsLikeCpp,
    ) -> ChatHandlerCxLikeCpp<'a> {
        let hub = HubMut {
            core: &mut self.core,
            catalogs: &mut self.catalogs,
            config: &mut self.config,
            fixtures: &mut self.fixtures,
        };
        ChatHandlerCxLikeCpp::new(hub, &mut self.social, policy, &NOOP_CHAT_MODULE_HOOKS)
    }
}
