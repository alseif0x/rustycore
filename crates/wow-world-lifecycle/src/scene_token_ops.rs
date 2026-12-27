// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Scene, conversation, and WoW Token market-price handlers (Part-2 Wave P2.6c / #48):
//! - `CMSG_SCENE_PLAYBACK_COMPLETE` (`SceneHandler.cpp:31-36`)
//! - `CMSG_SCENE_PLAYBACK_CANCELED` (`SceneHandler.cpp:38-43`)
//! - `CMSG_SCENE_TRIGGER_EVENT` (`SceneHandler.cpp:24-29`)
//! - `CMSG_CONVERSATION_LINE_STARTED` (`MiscHandler.cpp:1162-1170`)
//! - `CMSG_COMMERCE_TOKEN_GET_MARKET_PRICE` (`TokenHandler.cpp:32-43`)

use tracing::{debug, warn};
use wow_data::SpellStore;
use wow_data::spell::aura_types::SPELL_AURA_PLAY_SCENE;
use wow_entities::Player;
use wow_packet::packets::misc::{AuraInfoLikeCpp, AuraUpdate};
use wow_packet::packets::world_services::{
    CancelScene, CommerceTokenGetMarketPrice, CommerceTokenGetMarketPriceResponse,
    ConversationLineStarted, ScenePlaybackCanceled, ScenePlaybackComplete, SceneTriggerEvent,
};
use wow_packet::{ClientPacket, WorldPacket};
use wow_world_core::session::{
    SceneScriptCatalogViewLikeCpp, SceneScriptEventKindLikeCpp, SceneScriptEventLikeCpp,
    dispatch_scene_script_event_like_cpp, global_scene_script_registry_like_cpp,
};

use crate::data_service_handlers::DataServiceHandlerCxLikeCpp;

/// C++ `TokenHandler.cpp:37` default market price (30,000g in copper) and `TOKEN_RESULT_SUCCESS = 0`.
const DEFAULT_TOKEN_MARKET_PRICE_LIKE_CPP: u64 = 300_000_000;
const TOKEN_RESULT_SUCCESS_LIKE_CPP: u32 = 0;

/// C++ `SceneMgr::RemoveAurasDueToSceneId` (`SceneMgr.cpp:207-218`): removes only the first
/// matching `SPELL_AURA_PLAY_SCENE` (`430`) base aura whose misc value equals `scene_id`.
/// Returns the cleared visible slot (when the removed aura had a visible slot) so the caller can
/// emit `SMSG_AURA_UPDATE` outside the `MapManager` lock and before `SMSG_CANCEL_SCENE`.
fn remove_first_scene_aura_like_cpp(
    player: &mut Player,
    scene_id: u32,
    spell_store: Option<&SpellStore>,
) -> Option<u8> {
    if scene_id == 0 {
        return None;
    }
    let effect_matches =
        |spell_id: i32, difficulty_id: u8, effect_mask: u32, repr_misc: Option<i32>| -> bool {
            let Some(store) = spell_store else {
                return false;
            };
            let Some(effects) = store
                .effects_for_difficulty_like_cpp(spell_id, difficulty_id, None)
                .filter(|e| !e.is_empty())
                .or_else(|| store.get(spell_id).map(|info| info.effects.as_slice()))
            else {
                return false;
            };
            effects.iter().any(|eff| {
                eff.effect_aura == SPELL_AURA_PLAY_SCENE
                    && 1u32
                        .checked_shl(eff.effect_index)
                        .is_some_and(|bit| effect_mask & bit != 0)
                    && (repr_misc.unwrap_or(eff.effect_misc_value_1) as u32) == scene_id
            })
        };

    let mut visible_slots: Vec<u8> = player
        .unit()
        .subsystems()
        .auras
        .runtime_applications_like_cpp()
        .keys()
        .copied()
        .collect();
    visible_slots.sort_unstable();

    let mut matched_visible: Option<(u8, u32)> = None;
    for slot in visible_slots {
        let Some(aura) = player
            .unit()
            .subsystems()
            .auras
            .runtime_application_like_cpp(slot)
        else {
            continue;
        };
        if effect_matches(
            aura.spell_id,
            aura.difficulty_id,
            aura.effect_mask,
            aura.represented_misc_value,
        ) {
            matched_visible = Some((slot, aura.spell_id as u32));
            break;
        }
    }
    if let Some((slot, spell_id)) = matched_visible {
        let cleared = player.remove_player_visible_aura_like_cpp(slot).is_some();
        let applied_refs: Vec<_> = player
            .unit()
            .subsystems()
            .auras
            .applied_auras
            .iter()
            .copied()
            .filter(|aref| aref.slot == slot && aref.spell_id == spell_id)
            .collect();
        for aref in applied_refs {
            let _ = player
                .unit_mut()
                .subsystems_mut()
                .auras
                .remove_applied(aref);
        }
        return cleared.then_some(slot);
    }

    let mut applied_candidates: Vec<_> = player
        .unit()
        .subsystems()
        .auras
        .applied_aura_types
        .get(&SPELL_AURA_PLAY_SCENE)
        .cloned()
        .unwrap_or_default();
    applied_candidates.sort_by_key(|a| (a.slot, a.spell_id, a.effect_mask));
    let matched_applied = applied_candidates.into_iter().find(|aref| {
        match player
            .unit()
            .subsystems()
            .auras
            .applied_aura_misc_values
            .get(aref)
            .copied()
        {
            Some(misc) => (misc as u32) == scene_id,
            None => effect_matches(aref.spell_id as i32, 0, aref.effect_mask, None),
        }
    })?;
    let base_refs: Vec<_> = player
        .unit()
        .subsystems()
        .auras
        .applied_auras
        .iter()
        .copied()
        .filter(|aref| {
            aref.slot == matched_applied.slot
                && aref.spell_id == matched_applied.spell_id
                && aref.caster_guid == matched_applied.caster_guid
        })
        .collect();
    for aref in base_refs {
        let _ = player
            .unit_mut()
            .subsystems_mut()
            .auras
            .remove_applied(aref);
    }
    let matches_visible = player
        .unit()
        .subsystems()
        .auras
        .runtime_application_like_cpp(matched_applied.slot)
        .is_some_and(|a| a.spell_id as u32 == matched_applied.spell_id);
    if matches_visible
        && player
            .remove_player_visible_aura_like_cpp(matched_applied.slot)
            .is_some()
    {
        Some(matched_applied.slot)
    } else {
        None
    }
}

impl<'a> DataServiceHandlerCxLikeCpp<'a> {
    fn finish_scene_like_cpp(&mut self, scene_instance_id: u32, is_cancel: bool) {
        let spell_store = self.hub.shared().catalogs.spell_store().cloned();
        let outcome = self
            .hub
            .shared()
            .core
            .with_owned_player_mut_like_cpp(|player| {
                // C++ `SceneMgr.cpp:130, 152`: remove the scene instance before removing auras.
                let end = if is_cancel {
                    player
                        .gameplay_state_mut()
                        .scenes
                        .cancel_like_cpp(scene_instance_id)
                } else {
                    player
                        .gameplay_state_mut()
                        .scenes
                        .complete_like_cpp(scene_instance_id)
                }?;
                let removed_slot =
                    remove_first_scene_aura_like_cpp(player, end.scene_id, spell_store.as_deref());
                Some((player.guid(), removed_slot, end))
            })
            .flatten();
        if let Some((unit_guid, removed_slot, end)) = outcome {
            let pub_access = self.publication_like_cpp();
            if let Some(slot) = removed_slot {
                pub_access.send_packet(&AuraUpdate {
                    unit_guid,
                    update_all: false,
                    auras: vec![AuraInfoLikeCpp {
                        slot,
                        aura_data: None,
                    }],
                });
            }
            // C++ `SceneMgr.cpp:134-139, 156-160`: dispatch `OnScene{Cancel,Complete}` after
            // removing the scene instance & aura, and before `FadeToBlackscreen` `CancelScene`.
            let shared = self.hub.shared();
            let _ = dispatch_scene_script_event_like_cpp(
                shared.core,
                SceneScriptCatalogViewLikeCpp::from_session_catalogs_like_cpp(shared.catalogs),
                global_scene_script_registry_like_cpp(),
                &SceneScriptEventLikeCpp {
                    kind: if is_cancel {
                        SceneScriptEventKindLikeCpp::Cancel
                    } else {
                        SceneScriptEventKindLikeCpp::Complete
                    },
                    player_guid: unit_guid,
                    scene_instance_id,
                    scene_id: end.scene_id,
                    scene_package_id: end.scene_package_id,
                    playback_flags: end.playback_flags,
                    encrypted: end.encrypted,
                    script_id: end.script_id,
                    trigger_name: None,
                },
            );
            if end.send_cancel_scene {
                pub_access.send_packet(&CancelScene {
                    scene_instance_id: scene_instance_id as i32,
                });
            }
        }
    }

    /// `CMSG_SCENE_PLAYBACK_COMPLETE` (`0x321F`, `SceneHandler.cpp:31-36`, `SceneMgr.cpp:142-161`).
    pub async fn handle_scene_playback_complete(&mut self, mut pkt: WorldPacket) {
        match ScenePlaybackComplete::read(&mut pkt) {
            Ok(req) => {
                debug!(
                    account = self.hub.shared().core.account_id,
                    scene_instance_id = req.scene_instance_id,
                    "HandleScenePlaybackComplete"
                );
                self.finish_scene_like_cpp(req.scene_instance_id, false);
            }
            Err(error) => warn!("ScenePlaybackComplete parse failed: {error}"),
        }
    }

    /// `CMSG_SCENE_PLAYBACK_CANCELED` (`0x3220`, `SceneHandler.cpp:38-43`, `SceneMgr.cpp:117-140`).
    pub async fn handle_scene_playback_canceled(&mut self, mut pkt: WorldPacket) {
        match ScenePlaybackCanceled::read(&mut pkt) {
            Ok(req) => {
                debug!(
                    account = self.hub.shared().core.account_id,
                    scene_instance_id = req.scene_instance_id,
                    "HandleScenePlaybackCanceled"
                );
                self.finish_scene_like_cpp(req.scene_instance_id, true);
            }
            Err(error) => warn!("ScenePlaybackCanceled parse failed: {error}"),
        }
    }

    /// `CMSG_SCENE_TRIGGER_EVENT` (`0x3221`, `SceneHandler.cpp:24-29`, `SceneMgr.cpp:105-115`).
    pub async fn handle_scene_trigger_event(&mut self, mut pkt: WorldPacket) {
        match SceneTriggerEvent::read(&mut pkt) {
            Ok(req) => {
                debug!(
                    account = self.hub.shared().core.account_id,
                    scene_instance_id = req.scene_instance_id,
                    event = %req.event,
                    "HandleSceneTriggerEvent"
                );
                // C++ `SceneMgr::OnSceneTrigger`: ignore inactive scene instances.
                let active = self
                    .hub
                    .shared()
                    .core
                    .with_owned_player_like_cpp(|player| {
                        player
                            .gameplay_state()
                            .scenes
                            .get_scene_like_cpp(req.scene_instance_id)
                            .map(|scene| (player.guid(), scene))
                    })
                    .flatten();
                if let Some((player_guid, scene)) = active {
                    let shared = self.hub.shared();
                    let _ = dispatch_scene_script_event_like_cpp(
                        shared.core,
                        SceneScriptCatalogViewLikeCpp::from_session_catalogs_like_cpp(
                            shared.catalogs,
                        ),
                        global_scene_script_registry_like_cpp(),
                        &SceneScriptEventLikeCpp {
                            kind: SceneScriptEventKindLikeCpp::Trigger,
                            player_guid,
                            scene_instance_id: scene.scene_instance_id,
                            scene_id: scene.scene_id,
                            scene_package_id: scene.scene_package_id,
                            playback_flags: scene.playback_flags,
                            encrypted: scene.encrypted,
                            script_id: scene.script_id,
                            trigger_name: Some(req.event),
                        },
                    );
                }
            }
            Err(error) => warn!("SceneTriggerEvent parse failed: {error}"),
        }
    }

    /// `CMSG_CONVERSATION_LINE_STARTED` (`0x3546`, `MiscHandler.cpp:1162-1170`).
    /// Looks up the active `Conversation` on the player's current map, drops `MapManager`,
    /// and invokes `ScriptMgr::OnConversationLineStarted` (`no packet reply`).
    pub async fn handle_conversation_line_started(&mut self, mut pkt: WorldPacket) {
        match ConversationLineStarted::read(&mut pkt) {
            Ok(req) => {
                let core = self.hub.shared().core;
                let sender_guid = core.player_guid();
                let map_key = core.current_canonical_player_map_key_like_cpp();
                let conv_snapshot = map_key.and_then(|key| {
                    core.canonical_map_manager
                        .as_ref()?
                        .lock()
                        .ok()?
                        .find_map(key.map_id, key.instance_id)?
                        .map()
                        .with_conversation_like_cpp(req.conversation_guid, |conv| {
                            (
                                conv.world().object().entry(),
                                conv.script_name().to_string(),
                                key.map_id as u16,
                                key.instance_id,
                            )
                        })
                });
                debug!(
                    account = core.account_id,
                    conversation = %req.conversation_guid,
                    line_id = req.line_id,
                    found = conv_snapshot.is_some(),
                    "HandleConversationLineStarted"
                );
                if let Some((conversation_id, script_name, map_id, instance_id)) = conv_snapshot
                    && !script_name.is_empty()
                {
                    wow_world_core::session::global_conversation_script_registry_like_cpp()
                        .dispatch_like_cpp(
                            &wow_world_core::session::ConversationScriptEventLikeCpp {
                                kind: wow_world_core::session::ConversationScriptEventKindLikeCpp::LineStarted,
                                script_name,
                                conversation_guid: req.conversation_guid,
                                conversation_id,
                                map_id,
                                instance_id,
                                actor_guid: sender_guid,
                                line_id: Some(req.line_id),
                            },
                        );
                }
            }
            Err(error) => warn!("ConversationLineStarted parse failed: {error}"),
        }
    }

    /// `CMSG_COMMERCE_TOKEN_GET_MARKET_PRICE` (`0x36ED`, `TokenHandler.cpp:32-43`).
    pub async fn handle_commerce_token_get_market_price(&mut self, mut pkt: WorldPacket) {
        let req = match CommerceTokenGetMarketPrice::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!("CommerceTokenGetMarketPrice parse failed: {error}");
                return;
            }
        };
        self.publication_like_cpp()
            .send_packet(&CommerceTokenGetMarketPriceResponse {
                current_market_price: DEFAULT_TOKEN_MARKET_PRICE_LIKE_CPP,
                unk_int: req.unk_int,
                result: TOKEN_RESULT_SUCCESS_LIKE_CPP,
                auction_duration: 0,
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_market_price_constants_match_cpp() {
        assert_eq!(DEFAULT_TOKEN_MARKET_PRICE_LIKE_CPP, 300_000_000);
        assert_eq!(TOKEN_RESULT_SUCCESS_LIKE_CPP, 0);
    }

    #[test]
    fn p2_101_remove_first_scene_aura_matches_cpp_scene_mgr() {
        use std::time::Instant;
        use wow_core::ObjectGuid;
        use wow_data::{SpellEffectInfo, SpellInfo};
        use wow_entities::{
            AppliedAuraRef, AuraApplicationLikeCpp, SCENE_FLAG_NOT_CANCELABLE_LIKE_CPP,
        };

        let mut store = SpellStore::new();
        let make_spell = |spell_id: i32, scene_id: i32| SpellInfo {
            spell_id,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: 6,
            effect_base_points: 0,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![SpellEffectInfo {
                effect_index: 0,
                effect: 6,
                effect_aura: SPELL_AURA_PLAY_SCENE,
                effect_misc_value_1: scene_id,
                ..Default::default()
            }],
        };
        store.insert(70_001, make_spell(70_001, 55));
        store.insert(70_002, make_spell(70_002, 55));
        store.insert(70_003, make_spell(70_003, 99));

        let mut player = Player::new(None, false);
        let p_guid = ObjectGuid::create_player(1, 77);
        player.unit_mut().world_mut().object_mut().create(p_guid);

        let make_vis = |slot: u8, spell_id: i32| AuraApplicationLikeCpp {
            spell_id,
            difficulty_id: 0,
            caster_guid: p_guid,
            slot,
            duration_total: -1,
            duration_remaining: -1,
            stack_count: 1,
            aura_flags: 1,
            effect_mask: 0b01,
            aura_interrupt_flags: 0,
            aura_interrupt_flags2: 0,
            represented_effect: None,
            represented_amount: 0,
            represented_effect_amounts: Vec::new(),
            represented_misc_value: None,
            represented_multiplier: 1.0,
            applied_at: Instant::now(),
        };
        player.insert_player_visible_aura_like_cpp(make_vis(0, 70_003));
        player.insert_player_visible_aura_like_cpp(make_vis(1, 70_001));
        player.insert_player_visible_aura_like_cpp(make_vis(2, 70_002));
        let applied_1 = AppliedAuraRef::new(70_001, p_guid, 1, 1);
        player
            .unit_mut()
            .subsystems_mut()
            .auras
            .add_applied(applied_1);

        // `scene_id == 0` never removes auras.
        assert_eq!(
            remove_first_scene_aura_like_cpp(&mut player, 0, Some(&store)),
            None
        );
        // `NotCancelable` returns `None` from `cancel_like_cpp`, leaving auras untouched.
        let locked_inst = player
            .gameplay_state_mut()
            .scenes
            .allocate_like_cpp(55, SCENE_FLAG_NOT_CANCELABLE_LIKE_CPP);
        assert!(
            player
                .gameplay_state_mut()
                .scenes
                .cancel_like_cpp(locked_inst)
                .is_none()
        );
        assert_eq!(
            player
                .unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .len(),
            3
        );

        // Removes ONLY the first matching visible aura (slot 1) and its matching applied ref;
        // leaves non-matching slot 0 and second matching slot 2 intact (`SceneMgr.cpp:215`).
        assert_eq!(
            remove_first_scene_aura_like_cpp(&mut player, 55, Some(&store)),
            Some(1)
        );
        let vis = player
            .unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp();
        assert!(vis.contains_key(&0));
        assert!(!vis.contains_key(&1));
        assert!(vis.contains_key(&2));
        assert!(!player.unit().subsystems().auras.has_applied(applied_1));

        // Applied-only hidden scene aura is removed without returning a visible slot.
        let hidden = AppliedAuraRef::new(70_009, p_guid, 5, 1);
        let auras = &mut player.unit_mut().subsystems_mut().auras;
        auras.add_applied(hidden);
        auras.register_applied_aura_effect_like_cpp(hidden, SPELL_AURA_PLAY_SCENE, 0, 88);
        assert_eq!(
            remove_first_scene_aura_like_cpp(&mut player, 88, Some(&store)),
            None
        );
        assert!(!player.unit().subsystems().auras.has_applied(hidden));
    }
}
