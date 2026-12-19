// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! `AuraEffect::HandlePlayScene` (`SPELL_AURA_PLAY_SCENE = 430`,
//! `SpellAuraEffects.cpp:6110-6123`, `SceneMgr.cpp:36-81, 178-188, 241-247`).
//!
//! Recorded boundaries: mixed explicit+generic multi-effect aura grouping
//! (`execution_auras.rs`) and `ScriptMgr::OnSceneStart` remain deferred.

use wow_data::spell::aura_types::SPELL_AURA_PLAY_SCENE;
use wow_packet::packets::world_services::{CancelScene, PlayScene};
use wow_world_core::session::AllocatedSceneDeliveryLikeCpp;

use super::AuraRemovalCxLikeCpp;

impl AuraRemovalCxLikeCpp<'_> {
    fn play_scene_ids_like_cpp(
        &self,
        spell_id: i32,
        difficulty_id: u8,
        effect_mask: u32,
    ) -> Vec<u32> {
        let Some(spell_store) = self.spell_store.map(|store| store.as_ref()) else {
            return Vec::new();
        };
        let Some(effects) = spell_store
            .effects_for_difficulty_like_cpp(spell_id, difficulty_id, self.difficulty_store)
            .filter(|e| !e.is_empty())
            .or_else(|| spell_store.get(spell_id).map(|info| info.effects.as_slice()))
        else {
            return Vec::new();
        };
        effects
            .iter()
            .filter(|eff| {
                eff.effect_aura == SPELL_AURA_PLAY_SCENE
                    && 1u32
                        .checked_shl(eff.effect_index)
                        .is_some_and(|bit| effect_mask & bit != 0)
            })
            .filter_map(|eff| u32::try_from(eff.effect_misc_value_1).ok().filter(|&id| id > 0))
            .collect()
    }

    pub(super) fn apply_play_scene_phase_like_cpp(
        &self,
        spell_id: i32,
        difficulty_id: u8,
        effect_mask: u32,
    ) {
        let (Some(templates), Some(packages)) =
            (self.scene_template_store, self.scene_script_package_store)
        else {
            return;
        };
        let publication = self.player.packet_publication_like_cpp();
        for scene_id in self.play_scene_ids_like_cpp(spell_id, difficulty_id, effect_mask) {
            let Some(tpl) = templates.get_scene_template_like_cpp(scene_id) else {
                continue;
            };
            if !packages.contains(tpl.scene_package_id) {
                continue;
            }
            let Some(AllocatedSceneDeliveryLikeCpp::SendNow {
                scene_instance_id,
                location,
                transport_guid,
            }) = self.player.allocate_scene_for_aura_like_cpp(
                tpl.scene_id,
                tpl.playback_flags,
                tpl.scene_package_id,
                tpl.encrypted,
            )
            else {
                continue;
            };
            publication.send_packet(&PlayScene {
                scene_id: tpl.scene_id as i32,
                playback_flags: tpl.playback_flags,
                scene_instance_id,
                scene_script_package_id: tpl.scene_package_id as i32,
                transport_guid,
                location,
                encrypted: tpl.encrypted,
            });
        }
    }

    pub(super) fn remove_play_scene_phase_like_cpp(
        &self,
        spell_id: i32,
        difficulty_id: u8,
        effect_mask: u32,
    ) {
        let send_cancel = self.player.is_logged_in_like_cpp();
        let publication = self.player.packet_publication_like_cpp();
        for scene_id in self.play_scene_ids_like_cpp(spell_id, difficulty_id, effect_mask) {
            for scene_instance_id in self.player.cancel_scenes_by_id_for_aura_like_cpp(scene_id) {
                if send_cancel {
                    publication.send_packet(&CancelScene {
                        scene_instance_id: scene_instance_id as i32,
                    });
                }
            }
        }
    }
}
