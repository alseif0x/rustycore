// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Remaining Skill, Glyph, and Talent handlers (`SkillHandler.cpp`, Part-2 Wave P2.6a / #48):
//! `CMSG_UNLEARN_SKILL`, `CMSG_REMOVE_GLYPH`, and `CMSG_LEARN_PREVIEW_TALENTS`.

use tracing::{debug, warn};
use wow_packet::packets::item_extra::{LearnPreviewTalents, RemoveGlyph, UnlearnSkill};
use wow_packet::{ClientPacket, WorldPacket};

use crate::player_handlers::PlayerHandlerCxLikeCpp;

const MAX_GLYPH_SLOT_INDEX_LIKE_CPP: u8 = 6;

impl<'a> PlayerHandlerCxLikeCpp<'a> {
    /// `CMSG_UNLEARN_SKILL` (`0x34E5`, `SkillHandler.cpp:HandleUnlearnSkillOpcode`).
    pub async fn handle_unlearn_skill(&mut self, mut pkt: WorldPacket) {
        let req = match UnlearnSkill::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "UnlearnSkill parse failed: {error}"
                );
                return;
            }
        };
        let Ok(skill_id) = u16::try_from(req.skill_line) else {
            return;
        };
        let removed = self
            .hub
            .core
            .mutate_canonical_player_like_cpp(|player| {
                let target_id = u32::from(skill_id);
                let loaded = player.skill_records_loaded_like_cpp();
                let complete = player.skill_records_complete_like_cpp();
                let mut changed = false;
                let mut keyed = Vec::with_capacity(player.skill_records_like_cpp().len());
                for skill in player.skill_records_like_cpp() {
                    let Ok(key) = u16::try_from(skill.skill_line_id) else {
                        continue;
                    };
                    let mut next = skill.clone();
                    if next.skill_line_id == target_id
                        && next.state != wow_entities::PlayerSkillLoadState::Deleted
                    {
                        next.step = 0;
                        next.current_value = 0;
                        next.max_value = 0;
                        next.profession_slot = -1;
                        next.state = wow_entities::PlayerSkillLoadState::Deleted;
                        changed = true;
                    }
                    keyed.push((key, next));
                }
                if changed {
                    player.replace_represented_skill_records_like_cpp(keyed, loaded, complete);
                }
                changed
            })
            .unwrap_or(false);
        debug!(skill_id, removed, "UnlearnSkill processed");
    }

    /// `CMSG_REMOVE_GLYPH` (`0x3300`, `SkillHandler.cpp:HandleRemoveGlyphOpcode`).
    pub async fn handle_remove_glyph(&mut self, mut pkt: WorldPacket) {
        let req = match RemoveGlyph::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "RemoveGlyph parse failed: {error}"
                );
                return;
            }
        };
        if req.glyph_slot >= MAX_GLYPH_SLOT_INDEX_LIKE_CPP {
            return;
        }
        let active_group = self.hub.shared().represented_active_talent_group_like_cpp().unwrap_or(0);
        let glyph_snapshot = self
            .hub
            .core
            .mutate_canonical_player_like_cpp(|player| {
                let mut rt = player.talent_runtime_like_cpp().clone();
                let had_glyph = rt
                    .glyph_groups_snapshot_like_cpp()
                    .get(usize::from(active_group))
                    .and_then(|slots| slots.get(usize::from(req.glyph_slot)))
                    .is_some_and(|&id| id != 0);
                if had_glyph && rt.set_glyph_like_cpp(active_group, req.glyph_slot, 0) {
                    player.replace_talent_runtime_like_cpp(rt.clone());
                    Some(rt.glyph_groups_snapshot_like_cpp())
                } else {
                    None
                }
            })
            .flatten();
        let cleared = glyph_snapshot.is_some();
        if let Some(groups) = glyph_snapshot
            && let Some(port) = self
                .hub
                .core
                .directory
                .glyph_and_pet_talent_persistence
                .as_ref()
                .map(std::sync::Arc::clone)
            && let Some(guid_low) = self
                .hub
                .core
                .player_guid()
                .and_then(|g| u64::try_from(g.counter()).ok())
        {
            let mut rows = Vec::new();
            for (group_idx, slots) in groups.iter().enumerate() {
                for (slot_idx, &glyph_id) in slots.iter().enumerate() {
                    if glyph_id != 0 {
                        rows.push(wow_persistence::CharacterGlyphPersistRowLikeCpp {
                            guid_low,
                            talent_group: group_idx as u8,
                            glyph_slot: slot_idx as u8,
                            glyph_id,
                        });
                    }
                }
            }
            match port.save_character_glyphs_like_cpp(guid_low, rows).await {
                wow_persistence::ArenaPetPersistenceOutcomeLikeCpp::Committed => {}
                wow_persistence::ArenaPetPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                    reason,
                }
                | wow_persistence::ArenaPetPersistenceOutcomeLikeCpp::CommitOutcomeUnknown {
                    reason,
                } => {
                    warn!(
                        guid = guid_low,
                        glyph_slot = req.glyph_slot,
                        "RemoveGlyph character_glyphs write-through warning: {reason}"
                    );
                }
            }
        }
        debug!(glyph_slot = req.glyph_slot, cleared, "RemoveGlyph processed");
    }

    /// `CMSG_LEARN_PREVIEW_TALENTS` (`0x3553`, `SkillHandler.cpp:HandleLearnPreviewTalentsOpcode`).
    pub async fn handle_learn_preview_talents(&mut self, mut pkt: WorldPacket) {
        let req = match LearnPreviewTalents::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "LearnPreviewTalents parse failed: {error}"
                );
                return;
            }
        };
        if req.talents.is_empty() {
            return;
        }
        let active_group = self.hub.shared().represented_active_talent_group_like_cpp().unwrap_or(0);
        let learned = self
            .hub
            .core
            .mutate_canonical_player_like_cpp(|player| {
                let mut rt = player.talent_runtime_like_cpp().clone();
                let mut count = 0usize;
                for t in &req.talents {
                    if t.talent_id != 0 && rt.add_talent_like_cpp(active_group, t.talent_id, t.rank) {
                        count += 1;
                    }
                }
                if count > 0 {
                    player.replace_talent_runtime_like_cpp(rt);
                }
                count
            })
            .unwrap_or(0);
        debug!(requested = req.talents.len(), learned, "LearnPreviewTalents processed");
    }
}
