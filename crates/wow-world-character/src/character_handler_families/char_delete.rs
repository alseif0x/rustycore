// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Character handler family: character deletion (`HandleCharDeleteOpcode`).

use std::sync::Arc;

use tracing::{info, warn};
use wow_core::ObjectGuid;
use wow_core::guid::HighGuid;
use wow_packet::ServerPacket;
use wow_packet::packets::character::{CharDelete, DeleteChar, response_codes};
use wow_packet::packets::social::{FriendStatusPkt, FriendsResult};
use wow_persistence::{
    CharacterAdministrationPersistencePortLikeCpp, SocialPersistencePortLikeCpp,
};
use wow_social::guild::GuildRegistry;
use wow_world_instances::{ArenaTeamRegistryLikeCpp, global_arena_team_registry_like_cpp};

use crate::character_handlers::{CharDeleteStepLikeCpp, CharacterHandlerCxLikeCpp};

/// Return the C++ 3.4.3 `ResponseCodes` rejection if `guid` is still a guild leader or an arena
/// team captain (`WorldSession::HandleCharDeleteOpcode`, `CharacterHandler.cpp:945-959`).
///
/// Guild leadership is checked strictly before arena team captaincy, matching C++ order.
#[must_use]
fn char_delete_leadership_rejection_code_like_cpp(
    guid: ObjectGuid,
    guild_registry: Option<&GuildRegistry>,
    arena_registry: Option<&ArenaTeamRegistryLikeCpp>,
) -> Option<u8> {
    if let Some(guilds) = guild_registry
        && guilds
            .guild_id_for_player(&guid)
            .and_then(|guild_id| guilds.get_by_id(guild_id))
            .is_some_and(|guild| guild.is_leader(&guid))
    {
        return Some(response_codes::CHAR_DELETE_FAILED_GUILD_LEADER);
    }
    if let Some(arenas) = arena_registry
        && arenas.find_by_captain_like_cpp(guid).is_some()
    {
        return Some(response_codes::CHAR_DELETE_FAILED_ARENA_CAPTAIN);
    }
    None
}

impl CharacterHandlerCxLikeCpp<'_> {
    /// Handle CMSG_CHAR_DELETE — delete a character.
    ///
    /// C++ `HandleCharDeleteOpcode` resolves the character-administration port,
    /// refuses a character the account does not own, deletes the row, refreshes
    /// the login-DB `realmcharacters` count and answers. The port and the
    /// refresh belong to the World session's lifecycle state, so the thunk
    /// lends the port and runs the refresh where [`CharDeleteStepLikeCpp`]
    /// names it.
    pub async fn handle_char_delete(
        &mut self,
        port: Option<Arc<dyn CharacterAdministrationPersistencePortLikeCpp>>,
        pkt: CharDelete,
    ) -> CharDeleteStepLikeCpp {
        let social_port = self.social_persistence.clone();
        self.handle_char_delete_with_social_port_like_cpp(port, social_port, pkt)
            .await
    }

    pub async fn handle_char_delete_with_social_port_like_cpp(
        &mut self,
        port: Option<Arc<dyn CharacterAdministrationPersistencePortLikeCpp>>,
        social_port: Option<Arc<dyn SocialPersistencePortLikeCpp>>,
        pkt: CharDelete,
    ) -> CharDeleteStepLikeCpp {
        let port = match port {
            Some(port) => port,
            None => {
                self.hub.core.send_packet(&DeleteChar {
                    code: response_codes::CHAR_DELETE_FAILED,
                });
                return CharDeleteStepLikeCpp::Complete;
            }
        };

        // Verify the character belongs to this account
        if !self.hub.shared().core.is_legit_character(&pkt.guid) {
            warn!(
                "Account {} tried to delete non-owned character {:?}",
                self.hub.shared().core.account_id,
                pkt.guid
            );
            self.hub.core.send_packet(&DeleteChar {
                code: response_codes::CHAR_DELETE_FAILED,
            });
            return CharDeleteStepLikeCpp::Complete;
        }

        // Reject guild leaders and arena team captains before touching persistence
        // (`CharacterHandler.cpp:945-959`). Drop the arena registry guard strictly before
        // packet delivery or `.await`.
        let rejection_code = {
            let guilds = self.hub.shared().core.directory.guild_registry.as_deref();
            let arena_guard = global_arena_team_registry_like_cpp().lock().ok();
            char_delete_leadership_rejection_code_like_cpp(pkt.guid, guilds, arena_guard.as_deref())
        };
        if let Some(code) = rejection_code {
            self.hub.core.send_packet(&DeleteChar { code });
            return CharDeleteStepLikeCpp::Complete;
        }

        let account_id = self.hub.shared().core.account_id;
        // C++ `Player::DeleteFromDB` (`Player.cpp:3953-3965`): query `CHAR_SEL_CHAR_SOCIAL`
        // BEFORE the delete transaction removes `character_social` rows, but broadcast
        // `SMSG_FRIEND_STATUS(FRIEND_REMOVED)` strictly AFTER the delete commits (`Applied`).
        let friend_lister_counters: Vec<i64> = match social_port.as_ref() {
            Some(sp) => {
                sp.load_friend_lister_guids_like_cpp(pkt.guid.counter(), false)
                    .await
            }
            None => Vec::new(),
        };
        match port
            .delete_owned_character_like_cpp(pkt.guid.counter() as u64, account_id)
            .await
        {
            wow_persistence::CharacterAdministrationMutationOutcomeLikeCpp::Applied => {
                info!(
                    "Character {:?} deleted for account {}",
                    pkt.guid, account_id
                );
                self.hub.remove_legit_character(&pkt.guid);
                if !friend_lister_counters.is_empty() {
                    let online =
                        wow_world_core::session::directory::online_who_players_from_core_like_cpp(
                            self.hub.shared().core,
                        );
                    let targets: Vec<ObjectGuid> = online
                        .into_iter()
                        .filter(|p| {
                            p.guid != pkt.guid && friend_lister_counters.contains(&p.guid.counter())
                        })
                        .map(|p| p.guid)
                        .collect();
                    if !targets.is_empty() {
                        let account_guid = if account_id == 0 {
                            ObjectGuid::EMPTY
                        } else {
                            ObjectGuid::new(
                                (HighGuid::WowAccount as i64) << 58,
                                i64::from(account_id),
                            )
                        };
                        let bytes = FriendStatusPkt {
                            result: FriendsResult::Removed,
                            guid: pkt.guid,
                            account_guid,
                            virtual_realm_address: self.hub.shared().core.virtual_realm_address(),
                            status: 0,
                            area_id: 0,
                            level: 0,
                            class_id: 0,
                            notes: String::new(),
                        }
                        .to_bytes();
                        let _ = wow_world_core::session::directory::send_realm_packet_to_guids_from_core_like_cpp(
                            self.hub.shared().core,
                            &targets,
                            &bytes,
                        );
                    }
                }

                // Clean up guild petitions owned by or signed by the deleted character
                // (`PetitionMgr::RemovePetitionsByOwner` / `RemoveSignaturesBySigner`,
                // `PetitionMgr.cpp:142-175`).
                let guild_registry = self.hub.shared().core.directory.guild_registry.clone();
                let guild_port = self.hub.shared().core.directory.guild_persistence.clone();
                if let Some(guilds) = guild_registry.as_ref() {
                    let _ = guilds.remove_petitions_by_owner(&pkt.guid);
                    let affected = guilds.remove_signatures_by_signer(&pkt.guid);
                    for (petition_guid, owner_guid) in affected {
                        if let Some(petition) = guilds.get_petition(&petition_guid) {
                            use wow_packet::ServerPacket;
                            let query_pkt =
                                wow_packet::packets::guild::QueryPetitionFoundResponse {
                                    petition_id: petition.petition_id() as u32,
                                    petitioner: petition.owner_guid,
                                    min_signatures: wow_social::guild::DEFAULT_MIN_PETITION_SIGNS
                                        as i32,
                                    max_signatures: wow_social::guild::DEFAULT_MIN_PETITION_SIGNS
                                        as i32,
                                    title: petition.title,
                                    body_text: String::new(),
                                    static_type: 0,
                                };
                            wow_world_core::session::directory::send_realm_packet_to_guids_from_core_like_cpp(
                                self.hub.shared().core,
                                &[owner_guid],
                                &query_pkt.to_bytes(),
                            );
                        }
                    }
                }
                if let Some(port) = guild_port {
                    let char_low = pkt.guid.counter() as u64;
                    let _ = port.delete_petitions_by_owner_like_cpp(char_low).await;
                    let _ = port.delete_signatures_by_signer_like_cpp(char_low).await;
                }

                // Update realmcharacters count in login DB
                CharDeleteStepLikeCpp::RefreshRealmCharacters
            }
            wow_persistence::CharacterAdministrationMutationOutcomeLikeCpp::Failed { reason } => {
                warn!("Failed to delete character: {reason}");
                self.hub.core.send_packet(&DeleteChar {
                    code: response_codes::CHAR_DELETE_FAILED,
                });
                CharDeleteStepLikeCpp::Complete
            }
        }
    }

    /// C++ `HandleCharDeleteOpcode` tail: the host refreshed the login-DB
    /// `realmcharacters` count, so the success result may be published.
    pub fn publish_char_delete_success_like_cpp(&mut self) {
        self.hub.core.send_packet(&DeleteChar {
            code: response_codes::CHAR_DELETE_SUCCESS,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_social::guild::GuildMemberSeed;
    use wow_world_instances::{
        ArenaTeamBracketLikeCpp, ArenaTeamEntryLikeCpp, ArenaTeamRecordLikeCpp,
    };

    fn arena_entry(team_id: u32, captain_guid: ObjectGuid) -> ArenaTeamEntryLikeCpp {
        ArenaTeamEntryLikeCpp {
            record: ArenaTeamRecordLikeCpp {
                team_id,
                bracket: ArenaTeamBracketLikeCpp::TwoVsTwo,
                rating: 1500,
                week_games: 0,
                week_wins: 0,
                season_games: 0,
                season_wins: 0,
                rank: 0,
                members: Vec::new(),
            },
            name: "Guards".to_string(),
            captain_guid,
            background_color: 0,
            emblem_style: 0,
            emblem_color: 0,
            border_style: 0,
            border_color: 0,
        }
    }

    #[test]
    fn rejects_guild_leader_before_arena_captain_and_allows_non_leaders() {
        let leader = ObjectGuid::create_player(1, 66_001);
        let captain_only = ObjectGuid::create_player(1, 66_002);
        let plain = ObjectGuid::create_player(1, 66_003);

        let guilds = GuildRegistry::new();
        let seed = GuildMemberSeed {
            guid: leader,
            account_id: 1,
            name: "Leader".to_string(),
            level: 80,
            class_id: 1,
            race_id: 1,
            gender: 0,
            area_id: 12,
            online: true,
            now_unix: 1000,
        };
        let _ = guilds.create_guild("Order", seed, 1000).unwrap();

        let mut arenas = ArenaTeamRegistryLikeCpp::new();
        arenas.insert(arena_entry(10, leader));
        arenas.insert(arena_entry(11, captain_only));

        // Guild leader takes precedence over arena captain (`CharacterHandler.cpp:945-959`).
        assert_eq!(
            char_delete_leadership_rejection_code_like_cpp(leader, Some(&guilds), Some(&arenas)),
            Some(response_codes::CHAR_DELETE_FAILED_GUILD_LEADER)
        );
        assert_eq!(
            char_delete_leadership_rejection_code_like_cpp(
                captain_only,
                Some(&guilds),
                Some(&arenas),
            ),
            Some(response_codes::CHAR_DELETE_FAILED_ARENA_CAPTAIN)
        );
        assert_eq!(
            char_delete_leadership_rejection_code_like_cpp(plain, Some(&guilds), Some(&arenas)),
            None
        );
        assert!(arenas.remove(11).is_some());
        assert_eq!(
            char_delete_leadership_rejection_code_like_cpp(
                captain_only,
                Some(&guilds),
                Some(&arenas),
            ),
            None
        );
    }
}
