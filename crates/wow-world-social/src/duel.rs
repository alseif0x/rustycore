//! Represented duel operations owned by the Social boundary.

#[cfg(any(test, feature = "test-fixtures"))]
use crate::{
    RepresentedCanDuelSpellCastLikeCpp, RepresentedDuelAcceptedLikeCpp,
    RepresentedDuelCancelOutcomeLikeCpp, RepresentedDuelCancelledLikeCpp,
    RepresentedDuelRequestedLikeCpp, SPELL_DUEL_BEG_LIKE_CPP,
};
use crate::{SPELL_DUEL_LIKE_CPP, SPELL_MOUNTED_DUEL_LIKE_CPP, SessionSocialLimits};
use std::sync::Arc;
use wow_core::ObjectGuid;
use wow_world_core::session::{HubMut, HubRef, mailbox::SessionCommand};

/// C++ `DUEL_COUNTDOWN` before `SMSG_DUEL_COUNTDOWN`.
pub const DUEL_COUNTDOWN_MS_LIKE_CPP: u32 = 3000;

/// Award C++ 3.4.3 `CriteriaType::WinDuel` (`76`) to `winner_guid` and
/// `CriteriaType::LoseDuel` (`77`) to `loser_guid` upon `DUEL_WON` (`Player.cpp:7588-7590`).
///
/// Lock discipline: mutates canonical `Player` achievement state under the short map lock
/// and delivers `SMSG_CRITERIA_UPDATE` / `SMSG_ACHIEVEMENT_EARNED` strictly outside locks.
pub fn award_duel_won_criteria_like_cpp(
    hub: HubRef<'_>,
    winner_guid: ObjectGuid,
    loser_guid: ObjectGuid,
) {
    use wow_packet::ServerPacket;
    use wow_packet::packets::misc::{
        AchievementEarned, AchievementProgress, CriteriaUpdate, EarnedAchievement,
    };
    use wow_world_core::session::{CriteriaProgressModeLikeCpp, CriteriaTypeLikeCpp};

    let local_guid = hub.core.player_guid();
    let award_one = |target_guid: ObjectGuid, ctype: CriteriaTypeLikeCpp| {
        if target_guid.is_empty() {
            return;
        }
        if local_guid == Some(target_guid) {
            let _ = hub.update_achievement_criteria_like_cpp(ctype, 1);
            return;
        }
        let Some(catalog) = hub.core.directory.criteria_tree_catalog.as_ref() else {
            return;
        };
        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let outcome = hub
            .core
            .mutate_canonical_player_by_guid_like_cpp(target_guid, |player| {
                if player.is_game_master_like_cpp() {
                    return Default::default();
                }
                let is_alliance = matches!(
                    player.unit().data().race,
                    1 | 3 | 4 | 7 | 11 | 22 | 25 | 29 | 30 | 32 | 34 | 37 | 52
                );
                catalog.evaluate_event_on_player_like_cpp(
                    player,
                    ctype,
                    0,
                    1,
                    CriteriaProgressModeLikeCpp::Accumulate,
                    is_alliance,
                    now_secs,
                )
            })
            .unwrap_or_default();
        if outcome.criteria_updated.is_empty() && outcome.achievements_earned.is_empty() {
            return;
        }
        let offset = hub.core.account_state.timezone_offset_minutes;
        let packed_date = wow_core::pack_session_wow_time(now_secs as i64, offset);
        for &(criteria_id, quantity) in &outcome.criteria_updated {
            let pkt = CriteriaUpdate(AchievementProgress {
                id: criteria_id,
                player: target_guid,
                quantity,
                packed_date,
            });
            let _ = wow_world_core::session::directory::send_online_packet_from_core_like_cpp(
                hub.core,
                target_guid,
                pkt.to_bytes(),
            );
        }
        let realm = hub.core.virtual_realm_address();
        for &achievement_id in &outcome.achievements_earned {
            let pkt = AchievementEarned(EarnedAchievement {
                id: achievement_id,
                packed_date,
                owner: target_guid,
                realm,
            });
            let _ = wow_world_core::session::directory::send_online_packet_from_core_like_cpp(
                hub.core,
                target_guid,
                pkt.to_bytes(),
            );
        }
    };

    award_one(winner_guid, CriteriaTypeLikeCpp::WinDuel);
    award_one(loser_guid, CriteriaTypeLikeCpp::LoseDuel);
}

impl SessionSocialLimits {
    pub fn canonical_player_duel_in_progress_like_cpp(
        &self,
        hub: HubRef<'_>,
        guid: ObjectGuid,
        opponent: ObjectGuid,
    ) -> Option<bool> {
        let map_id = u32::from(hub.core.player_map_id_like_cpp());
        let manager = Arc::clone(hub.core.canonical_map_manager.as_ref()?);
        let manager = manager.lock().ok()?;
        let mut result = None;
        manager.do_for_all_maps_with_map_id(map_id, |managed| {
            if result.is_none() {
                result = managed
                    .map()
                    .get_typed_player(guid)
                    .map(|player| player.is_dueling_opponent_in_progress_like_cpp(opponent));
            }
        });
        result
    }

    fn represented_target_can_duel_like_cpp(
        &self,
        hub: HubRef<'_>,
        target_guid: ObjectGuid,
    ) -> Option<bool> {
        let manager = hub.core.canonical_map_manager.as_ref()?;
        let Ok(manager) = manager.lock() else {
            return None;
        };
        let mut result = None;
        manager.do_for_all_maps(|managed| {
            if result.is_none()
                && let Some(player) = managed.map().get_typed_player(target_guid)
            {
                result = Some(player.duel_info_like_cpp().is_none());
            }
        });
        result
    }

    pub fn handle_can_duel_like_cpp(
        &mut self,
        hub: &mut HubMut<'_>,
        target_guid: ObjectGuid,
        to_the_death: bool,
    ) {
        let Some(result) = self.represented_target_can_duel_like_cpp(hub.shared(), target_guid)
        else {
            return;
        };

        hub.core
            .send_packet(&wow_packet::packets::misc::CanDuelResult {
                target_guid,
                result,
            });

        if result {
            let Some(mounted) = hub.shared().resolved_player_mounted_like_cpp() else {
                return;
            };
            let spell_id = if mounted {
                SPELL_MOUNTED_DUEL_LIKE_CPP
            } else {
                SPELL_DUEL_LIKE_CPP
            };
            #[cfg(any(test, feature = "test-fixtures"))]
            self.duel_test_fixture_like_cpp
                .represented_can_duel_spell_casts_like_cpp
                .push(RepresentedCanDuelSpellCastLikeCpp {
                    target_guid,
                    spell_id,
                    to_the_death,
                });

            // C++ `WorldSession::HandleCanDuel` (`DuelHandler.cpp:41-47`): when the
            // session owns a live player on the canonical map, execute the duel spell
            // (`SPELL_DUEL` / `SPELL_MOUNTED_DUEL`) to spawn the arbiter flag & send
            // `SMSG_DUEL_REQUESTED`.
            if let Some(caster_guid) = hub.core.player_guid()
                && caster_guid != target_guid
            {
                let gameobject_entry = hub
                    .catalogs
                    .spell_store()
                    .and_then(|store| store.get(spell_id as i32))
                    .and_then(|info| {
                        info.effects.iter().find_map(|eff| {
                            (eff.effect == wow_data::spell::spell_effect_types::SPELL_EFFECT_DUEL
                                && eff.effect_misc_value_1 > 0)
                                .then_some(eff.effect_misc_value_1 as u32)
                        })
                    })
                    .unwrap_or(wow_world_entities::DUEL_FLAG_DEFAULT_ENTRY_LIKE_CPP);
                self.execute_live_can_duel_spell_like_cpp(
                    hub,
                    caster_guid,
                    target_guid,
                    spell_id,
                    gameobject_entry,
                    to_the_death,
                );
            }
        }
    }

    fn execute_live_can_duel_spell_like_cpp(
        &mut self,
        hub: &mut HubMut<'_>,
        caster_guid: ObjectGuid,
        target_guid: ObjectGuid,
        spell_id: u32,
        gameobject_entry: u32,
        to_the_death: bool,
    ) {
        let Some((caster_has_duel, caster_area_id)) = hub
            .core
            .mutate_canonical_player_by_guid_like_cpp(caster_guid, |player| {
                let area = player.unit().world().area_id();
                let area = if area != 0 {
                    area
                } else {
                    player.gameplay_state().world_local.area_id_like_cpp()
                };
                (player.duel_info_like_cpp().is_some(), area)
            })
        else {
            return;
        };
        if caster_has_duel {
            return;
        }
        let caster_account_guid =
            wow_world_core::account_mute_registry::account_guid_from_core_like_cpp(hub.core);
        let Some((target_has_duel, target_ignores_caster, target_area_id)) = hub
            .core
            .mutate_canonical_player_by_guid_like_cpp(target_guid, |player| {
                let area = {
                    let a = player.unit().world().area_id();
                    if a != 0 {
                        a
                    } else {
                        player.gameplay_state().world_local.area_id_like_cpp()
                    }
                };
                (
                    player.duel_info_like_cpp().is_some(),
                    player
                        .gameplay_state()
                        .has_ignore_like_cpp(caster_guid, caster_account_guid),
                    area,
                )
            })
        else {
            return;
        };
        if target_has_duel || target_ignores_caster {
            return;
        }
        if let Some(area_store) = hub.catalogs.area_table_store() {
            let disallowed = area_store
                .get(caster_area_id)
                .is_some_and(|e| !e.allows_dueling_like_cpp())
                || area_store
                    .get(target_area_id)
                    .is_some_and(|e| !e.allows_dueling_like_cpp());
            if disallowed {
                hub.core
                    .send_packet(&wow_packet::packets::spell::CastFailed {
                        cast_id: ObjectGuid::EMPTY,
                        spell_id: spell_id as i32,
                        visual: Default::default(),
                        reason: wow_constants::SpellCastResult::NoDueling as i32,
                        fail_arg1: 0,
                        fail_arg2: 0,
                    });
                return;
            }
        }
        let map_id = hub.core.player_map_id_like_cpp();
        let arbiter_guid = ObjectGuid::create_world_object(
            wow_core::guid::HighGuid::GameObject,
            0,
            1,
            map_id,
            0,
            gameobject_entry,
            i64::from(spell_id),
        );
        if !wow_world_entities::spawn_duel_arbiter_from_core_like_cpp(
            hub.core,
            caster_guid,
            target_guid,
            gameobject_entry,
            spell_id,
            arbiter_guid,
            to_the_death,
        ) {
            return;
        }
        self.set_represented_duel_arbiter_guid_like_cpp(hub, Some(arbiter_guid));
        let requested_by_wow_account = ObjectGuid::create_global(
            wow_core::guid::HighGuid::WowAccount,
            0,
            hub.core.account_id as i64,
        );
        use wow_packet::ServerPacket;
        let packet_bytes = wow_packet::packets::misc::DuelRequested {
            arbiter_guid,
            requested_by_guid: caster_guid,
            requested_by_wow_account,
            to_the_death,
        }
        .to_bytes();
        hub.core.send_raw_packet(&packet_bytes);
        hub.core.try_send_connected_player_command_like_cpp(
            target_guid,
            SessionCommand::SendRepresentedDuelRequestedLikeCpp(
                wow_world_core::session::mailbox::SendRepresentedDuelRequestedLikeCppCommand {
                    arbiter_guid,
                    packet_bytes,
                },
            ),
        );
    }

    pub fn set_represented_duel_arbiter_guid_like_cpp(
        &mut self,
        hub: &mut HubMut<'_>,
        guid: Option<ObjectGuid>,
    ) {
        let canonical = hub
            .core
            .with_owned_player_mut_like_cpp(|player| player.set_duel_arbiter_like_cpp(guid))
            .is_some();
        #[cfg(any(test, feature = "test-fixtures"))]
        if !canonical && hub.core.player_handle_like_cpp.is_none() {
            self.duel_test_fixture_like_cpp
                .represented_duel_arbiter_guid_like_cpp = guid;
        }
        #[cfg(not(any(test, feature = "test-fixtures")))]
        let _ = canonical;
    }

    pub fn resolved_represented_duel_arbiter_guid_like_cpp(
        &self,
        hub: HubRef<'_>,
    ) -> Option<Option<ObjectGuid>> {
        let canonical = hub
            .core
            .with_owned_player_like_cpp(|player| player.duel_arbiter_like_cpp());
        if canonical.is_some() {
            return canonical;
        }
        #[cfg(any(test, feature = "test-fixtures"))]
        if hub.core.player_handle_like_cpp.is_none() {
            return Some(
                self.duel_test_fixture_like_cpp
                    .represented_duel_arbiter_guid_like_cpp,
            );
        }
        None
    }

    pub fn represented_current_duel_info_like_cpp(
        &mut self,
        hub: &mut HubMut<'_>,
    ) -> Option<wow_entities::PlayerDuelInfoLikeCpp> {
        hub.core
            .mutate_canonical_player_like_cpp(|player| player.duel_info_like_cpp())
            .flatten()
    }

    pub fn represented_duel_opponent_info_like_cpp(
        &mut self,
        hub: &mut HubMut<'_>,
        opponent_guid: ObjectGuid,
    ) -> Option<wow_entities::PlayerDuelInfoLikeCpp> {
        hub.core
            .mutate_canonical_player_by_guid_like_cpp(opponent_guid, |player| {
                player.duel_info_like_cpp()
            })
            .flatten()
    }

    fn clear_represented_duel_like_cpp(&mut self, hub: &mut HubMut<'_>, player_guid: ObjectGuid) {
        let cleared_cp = hub
            .core
            .mutate_canonical_player_by_guid_like_cpp(player_guid, |player| {
                player.clear_duel_like_cpp();
                // C++ `Player::DuelComplete` (`Player.cpp:7639-7640`):
                // clear combo points for both duel participants.
                let unit = player.unit_mut();
                if unit
                    .get_power_index(wow_constants::PowerType::ComboPoints)
                    .is_some()
                    && unit.get_power(wow_constants::PowerType::ComboPoints) != 0
                {
                    unit.set_power(wow_constants::PowerType::ComboPoints, 0);
                    return true;
                }
                false
            })
            .unwrap_or(false);
        if cleared_cp {
            use wow_packet::ServerPacket;
            let pkt = wow_packet::packets::combat::PowerUpdate {
                guid: player_guid,
                powers: vec![(0, wow_constants::PowerType::ComboPoints as u8)],
            };
            if hub.core.player_guid() == Some(player_guid) {
                hub.core.send_packet(&pkt);
            } else {
                let _ = wow_world_core::session::directory::send_online_packet_from_core_like_cpp(
                    hub.core,
                    player_guid,
                    pkt.to_bytes(),
                );
            }
        }
    }

    pub fn send_represented_duel_countdown_to_opponent_like_cpp(
        &self,
        hub: HubRef<'_>,
        opponent_guid: ObjectGuid,
        packet_bytes: Vec<u8>,
    ) {
        hub.core.try_send_connected_player_command_like_cpp(
            opponent_guid,
            SessionCommand::SendRepresentedDuelCountdownLikeCpp(
                wow_world_core::session::mailbox::SendRepresentedDuelCountdownLikeCppCommand {
                    packet_bytes,
                },
            ),
        );
    }

    pub fn handle_duel_cancelled_like_cpp(&mut self, hub: &mut HubMut<'_>) -> bool {
        let Some(player_guid) = hub.core.player_guid() else {
            return false;
        };
        let Some(duel) = self.represented_current_duel_info_like_cpp(hub) else {
            return false;
        };
        if duel.state == wow_entities::PlayerDuelStateLikeCpp::Completed {
            return false;
        }

        let opponent_guid = duel.opponent;
        let was_in_progress = duel.state == wow_entities::PlayerDuelStateLikeCpp::InProgress;
        let complete_type = if was_in_progress {
            wow_entities::PlayerDuelCompleteTypeLikeCpp::Won
        } else {
            wow_entities::PlayerDuelCompleteTypeLikeCpp::Interrupted
        };
        #[cfg(any(test, feature = "test-fixtures"))]
        let outcome = if was_in_progress {
            RepresentedDuelCancelOutcomeLikeCpp::Surrendered
        } else {
            RepresentedDuelCancelOutcomeLikeCpp::Interrupted
        };
        #[cfg(any(test, feature = "test-fixtures"))]
        let beg_spell_id = (outcome == RepresentedDuelCancelOutcomeLikeCpp::Surrendered)
            .then_some(SPELL_DUEL_BEG_LIKE_CPP);

        let completed = wow_world_entities::complete_player_duel_from_core_like_cpp(
            hub.core,
            player_guid,
            complete_type,
            was_in_progress,
        );
        if !completed.completed {
            self.clear_represented_duel_like_cpp(hub, player_guid);
            self.clear_represented_duel_like_cpp(hub, opponent_guid);
            if was_in_progress {
                award_duel_won_criteria_like_cpp(hub.shared(), opponent_guid, player_guid);
            }
        }
        #[cfg(any(test, feature = "test-fixtures"))]
        self.duel_test_fixture_like_cpp
            .represented_duel_cancels_like_cpp
            .push(RepresentedDuelCancelledLikeCpp {
                opponent_guid,
                outcome,
                beg_spell_id,
            });
        true
    }

    #[cfg(any(test, feature = "test-fixtures"))]
    pub(crate) fn record_represented_duel_request_for_test_like_cpp(
        &mut self,
        request: RepresentedDuelRequestedLikeCpp,
    ) {
        self.duel_test_fixture_like_cpp
            .represented_duel_requests_like_cpp
            .push(request);
    }

    #[cfg(any(test, feature = "test-fixtures"))]
    pub(crate) fn record_represented_duel_accept_for_test_like_cpp(
        &mut self,
        accepted: RepresentedDuelAcceptedLikeCpp,
    ) {
        self.duel_test_fixture_like_cpp
            .represented_duel_accepts_like_cpp
            .push(accepted);
    }

    #[cfg(any(test, feature = "test-fixtures"))]
    pub fn represented_duel_accepts_like_cpp(&self) -> &[RepresentedDuelAcceptedLikeCpp] {
        &self
            .duel_test_fixture_like_cpp
            .represented_duel_accepts_like_cpp
    }

    #[cfg(any(test, feature = "test-fixtures"))]
    pub fn represented_duel_cancels_like_cpp(&self) -> &[RepresentedDuelCancelledLikeCpp] {
        &self
            .duel_test_fixture_like_cpp
            .represented_duel_cancels_like_cpp
    }
}
