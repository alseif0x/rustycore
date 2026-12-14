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
        let cleared = self
            .hub
            .core
            .mutate_canonical_player_like_cpp(|player| {
                let mut rt = player.talent_runtime_like_cpp().clone();
                let changed = rt.set_glyph_like_cpp(active_group, req.glyph_slot, 0);
                if changed {
                    player.replace_talent_runtime_like_cpp(rt);
                }
                changed
            })
            .unwrap_or(false);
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
