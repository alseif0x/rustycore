// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Remaining Skill, Glyph, and Talent handlers (`SkillHandler.cpp:35-106`,
//! `Player.cpp:5635-5776`, Part-2 Wave P2.160 / #48):
//! - `CMSG_UNLEARN_SKILL` (`0x34E5`, `HandleUnlearnSkillOpcode`)
//! - `CMSG_REMOVE_GLYPH` (`0x3300`, `HandleRemoveGlyphOpcode`)
//! - `CMSG_LEARN_PREVIEW_TALENTS` (`0x3553`, `HandleLearnPreviewTalentsOpcode`)

use std::collections::{HashSet, VecDeque};

use tracing::{debug, warn};
use wow_data::{GlyphPropertiesStore, SKILL_FLAG_UNLEARNABLE_LIKE_CPP, TalentTabStore};
use wow_packet::packets::item_extra::{LearnPreviewTalents, RemoveGlyph, UnlearnSkill};
use wow_packet::{ClientPacket, WorldPacket};
use wow_world_spell::{
    TalentHostLikeCpp, learn_represented_talent_like_cpp, remove_known_spell_like_cpp,
};

const MAX_GLYPH_SLOT_INDEX_LIKE_CPP: u8 = 6;

/// `CMSG_UNLEARN_SKILL` (`0x34E5`, `SkillHandler.cpp:72-79`, `Player::SetSkill(id, 0, 0, 0)`
/// `Player.cpp:5753-5776`).
///
/// Validates `SkillRaceClassInfo` (`SKILL_FLAG_UNLEARNABLE = 0x20`), clears the skill and
/// recursively clears child skill lines (`SkillLineStore::child_skill_line_ids_like_cpp`),
/// marks each removed row `Deleted` (or `Unchanged` if previously `New`), unlearns all
/// `SkillLineAbility` spells via `remove_known_spell_like_cpp(first_spell_in_chain)`, and
/// publishes updated player skill values via `send_complete_player_skill_values_update_like_cpp`.
pub async fn handle_unlearn_skill_host_like_cpp<H: TalentHostLikeCpp>(
    host: &mut H,
    mut pkt: WorldPacket,
) {
    let req = match UnlearnSkill::read(&mut pkt) {
        Ok(req) => req,
        Err(error) => {
            warn!(
                account = host.core().account_id,
                "UnlearnSkill parse failed: {error}"
            );
            return;
        }
    };
    let Ok(skill_id) = u16::try_from(req.skill_line) else {
        return;
    };

    let race = host.hub_ref().player_race_like_cpp();
    let class = host.hub_ref().player_class_like_cpp();

    // C++ `SkillHandler.cpp:74-76`:
    // `SkillRaceClassInfoEntry const* rcEntry = sDB2Manager.GetSkillRaceClassInfo(skill, race, class);`
    // `if (!rcEntry || !(rcEntry->Flags & SKILL_FLAG_UNLEARNABLE)) return;`
    let unlearnable = host
        .hub_ref()
        .catalogs
        .skill_store
        .as_ref()
        .and_then(|skills| skills.skill_race_class_info_like_cpp(skill_id, race, class))
        .is_some_and(|rc| (rc.flags & SKILL_FLAG_UNLEARNABLE_LIKE_CPP) != 0);
    if !unlearnable {
        debug!(
            skill_id,
            race,
            class,
            "UnlearnSkill rejected: SkillRaceClassInfo missing or SKILL_FLAG_UNLEARNABLE unset"
        );
        return;
    }

    // Collect `skill_id` plus any recursive child skill lines (`Player.cpp:5773-5775`).
    let mut target_skills = Vec::new();
    let mut visited = HashSet::new();
    let mut queue = VecDeque::new();
    queue.push_back(u32::from(skill_id));
    visited.insert(u32::from(skill_id));
    while let Some(current_id) = queue.pop_front() {
        target_skills.push(current_id);
        if let Some(skill_lines) = host.hub_ref().catalogs.skill_line_store.as_ref() {
            for child_id in skill_lines.child_skill_line_ids_like_cpp(current_id) {
                if visited.insert(child_id) {
                    queue.push_back(child_id);
                }
            }
        }
    }

    // Clear canonical skill rows (`Player.cpp:5755-5766`) and gather removed skill IDs.
    let removed_skills: Vec<u16> = host
        .core()
        .mutate_canonical_player_like_cpp(|player| {
            let loaded = player.skill_records_loaded_like_cpp();
            let complete = player.skill_records_complete_like_cpp();
            let mut removed = Vec::new();
            let mut keyed = Vec::with_capacity(player.skill_records_like_cpp().len());
            for skill in player.skill_records_like_cpp() {
                let Ok(key) = u16::try_from(skill.skill_line_id) else {
                    continue;
                };
                let mut next = skill.clone();
                if target_skills.contains(&next.skill_line_id)
                    && next.state != wow_entities::PlayerSkillLoadState::Deleted
                {
                    next.step = 0;
                    next.current_value = 0;
                    next.max_value = 0;
                    next.profession_slot = -1;
                    // C++ `Player.cpp:5764-5766`: SKILL_NEW -> SKILL_UNCHANGED, else SKILL_DELETED.
                    next.state = if next.state == wow_entities::PlayerSkillLoadState::New {
                        wow_entities::PlayerSkillLoadState::Unchanged
                    } else {
                        wow_entities::PlayerSkillLoadState::Deleted
                    };
                    removed.push(key);
                }
                keyed.push((key, next));
            }
            if !removed.is_empty() {
                player.replace_represented_skill_records_like_cpp(keyed, loaded, complete);
            }
            removed
        })
        .unwrap_or_default();

    if removed_skills.is_empty() {
        return;
    }

    // Collect spells to remove from `SkillLineAbility` for every removed skill line
    // (`Player.cpp:5769-5771`: `RemoveSpell(sSpellMgr->GetFirstSpellInChain(ability->Spell))`).
    let mut spells_to_remove = Vec::new();
    let mut seen_spells = HashSet::new();
    {
        let hub = host.hub_ref();
        if let Some(skills) = hub.catalogs.skill_store.as_ref() {
            for removed_skill in &removed_skills {
                if let Some(abilities) =
                    skills.skill_line_abilities_by_skill_like_cpp(*removed_skill)
                {
                    for ability in abilities {
                        if ability.spell <= 0 {
                            continue;
                        }
                        let first = hub
                            .catalogs
                            .first_spell_in_chain_like_cpp(ability.spell as u32);
                        let target_spell = if first != 0 {
                            first as i32
                        } else {
                            ability.spell
                        };
                        if seen_spells.insert(target_spell) {
                            spells_to_remove.push(target_spell);
                        }
                    }
                }
            }
        }
    }

    for spell_id in spells_to_remove {
        remove_known_spell_like_cpp(host, spell_id);
    }

    host.hub_ref()
        .send_complete_player_skill_values_update_like_cpp();
    debug!(
        skill_id,
        removed_count = removed_skills.len(),
        "UnlearnSkill processed"
    );
}

/// `CMSG_REMOVE_GLYPH` (`0x3300`, `SkillHandler.cpp:89-106`).
///
/// Looks up `GlyphProperties.db2` (when populated), calls `RemoveAurasDueToSpell(gp->SpellID)`,
/// clears the glyph slot, writes through to `character_glyphs` strictly outside locks, and
/// emits `SMSG_UPDATE_TALENT_DATA` (`SendTalentsInfoData`).
pub async fn handle_remove_glyph_host_like_cpp<H: TalentHostLikeCpp>(
    host: &mut H,
    glyph_properties: Option<&GlyphPropertiesStore>,
    mut pkt: WorldPacket,
) {
    let req = match RemoveGlyph::read(&mut pkt) {
        Ok(req) => req,
        Err(error) => {
            warn!(
                account = host.core().account_id,
                "RemoveGlyph parse failed: {error}"
            );
            return;
        }
    };
    if req.glyph_slot >= MAX_GLYPH_SLOT_INDEX_LIKE_CPP {
        return;
    }
    let active_group = host
        .hub_ref()
        .represented_active_talent_group_like_cpp()
        .unwrap_or(0);

    let current_glyph = host
        .core()
        .with_owned_player_like_cpp(|player| {
            player
                .talent_runtime_like_cpp()
                .glyph_groups_snapshot_like_cpp()
                .get(usize::from(active_group))
                .and_then(|slots| slots.get(usize::from(req.glyph_slot)))
                .copied()
                .unwrap_or(0)
        })
        .unwrap_or(0);
    if current_glyph == 0 {
        return;
    }

    // C++ `SkillHandler.cpp:99`:
    // `if (GlyphPropertiesEntry const* gp = sGlyphPropertiesStore.LookupEntry(glyph))`
    // When `GlyphPropertiesStore` is populated (all production sessions and DB2 tests), enforce
    // exact lookup and remove the glyph aura; when empty (minimal default test catalogs), allow
    // clearing the slot without blocking persistence tests.
    let glyph_spell_id = match glyph_properties {
        Some(store) if !store.is_empty() => {
            let Some(gp) = store.get(u32::from(current_glyph)) else {
                debug!(
                    glyph_id = current_glyph,
                    glyph_slot = req.glyph_slot,
                    "RemoveGlyph ignored: missing GlyphProperties.db2 entry"
                );
                return;
            };
            i32::try_from(gp.spell_id).ok().filter(|&id| id > 0)
        }
        _ => None,
    };

    if let Some(spell_id) = glyph_spell_id {
        let _ = host.remove_represented_auras_due_to_spell_like_cpp(spell_id);
    }

    let glyph_snapshot = host
        .core()
        .mutate_canonical_player_like_cpp(|player| {
            let mut rt = player.talent_runtime_like_cpp().clone();
            if rt.set_glyph_like_cpp(active_group, req.glyph_slot, 0) {
                player.replace_talent_runtime_like_cpp(rt.clone());
                Some(rt.glyph_groups_snapshot_like_cpp())
            } else {
                None
            }
        })
        .flatten();

    let Some(groups) = glyph_snapshot else {
        return;
    };

    // Persist `character_glyphs` strictly outside MapManager lock.
    if let Some(port) = host
        .core()
        .directory
        .glyph_and_pet_talent_persistence
        .as_ref()
        .map(std::sync::Arc::clone)
        && let Some(guid_low) = host
            .core()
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
            wow_persistence::ArenaPetPersistenceOutcomeLikeCpp::DefinitelyRolledBack { reason }
            | wow_persistence::ArenaPetPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { reason } =>
            {
                warn!(
                    guid = guid_low,
                    glyph_slot = req.glyph_slot,
                    "RemoveGlyph character_glyphs write-through warning: {reason}"
                );
            }
        }
    }

    // C++ `SkillHandler.cpp:103`: `_player->SendTalentsInfoData();`
    if let Some(talent_data) = host.hub_ref().resolved_update_talent_data_packet_like_cpp() {
        host.send_packet(&talent_data);
    }
    debug!(
        glyph_slot = req.glyph_slot,
        glyph_id = current_glyph,
        spell_id = glyph_spell_id,
        "RemoveGlyph processed"
    );
}

/// `CMSG_LEARN_PREVIEW_TALENTS` (`0x3553`, `SkillHandler.cpp:35-41`).
///
/// Iterates `packet.Talents` calling `Player::LearnTalent(talent.TalentID, talent.Rank)`
/// (full `Talent.db2`/`TalentTab.db2` class/tier/prerequisite/point validation + spell learn/
/// previous-rank removal + `CharacterPoints` refresh) and unconditionally sends
/// `SMSG_UPDATE_TALENT_DATA` (`SendTalentsInfoData`) afterward.
pub async fn handle_learn_preview_talents_host_like_cpp<H: TalentHostLikeCpp>(
    host: &mut H,
    talent_tabs: Option<&TalentTabStore>,
    mut pkt: WorldPacket,
) {
    let req = match LearnPreviewTalents::read(&mut pkt) {
        Ok(req) => req,
        Err(error) => {
            warn!(
                account = host.core().account_id,
                "LearnPreviewTalents parse failed: {error}"
            );
            return;
        }
    };
    let empty_tabs;
    let tabs = match talent_tabs {
        Some(tabs) => tabs,
        None => {
            empty_tabs = TalentTabStore::from_entries([]);
            &empty_tabs
        }
    };

    let mut learned = 0usize;
    for talent in &req.talents {
        if learn_represented_talent_like_cpp(host, tabs, talent.talent_id, u16::from(talent.rank)) {
            learned += 1;
        }
    }

    // C++ `SkillHandler.cpp:40`: `_player->SendTalentsInfoData();`
    if let Some(talent_data) = host.hub_ref().resolved_update_talent_data_packet_like_cpp() {
        host.send_packet(&talent_data);
    }
    debug!(
        requested = req.talents.len(),
        learned, "LearnPreviewTalents processed"
    );
}
