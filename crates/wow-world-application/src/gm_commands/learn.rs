// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Spell learning and unlearning GM commands (`cs_learn.cpp`).

use wow_data::spell::spell_effect_types::{SPELL_EFFECT_SKILL, SPELL_EFFECT_SKILL_STEP};
use wow_data::{
    SKILL_FLAG_ALWAYS_MAX_VALUE_LIKE_CPP, SkillRangeTypeLikeCpp, SpellLearnSkillLookupLikeCpp,
    SpellLearnSkillNodeLikeCpp,
};
use wow_entities::{PlayerKnownSpellRecord, PlayerSpellLoadState};
use wow_world_social::command_parser::{parse_id_or_hyperlink_like_cpp, tokenize_gm_args_like_cpp};
use wow_world_spell::{
    SpellbookHostLikeCpp, learn_dependent_known_spell_like_cpp, remove_known_spell_like_cpp,
};

fn resolve_gm_learn_skill_node_like_cpp<H: SpellbookHostLikeCpp>(
    host: &H,
    spell_id: u32,
) -> Option<SpellLearnSkillNodeLikeCpp> {
    let hub = host.hub_ref();
    if let SpellLearnSkillLookupLikeCpp::Present(node) =
        hub.catalogs.spell_learn_skill_lookup_like_cpp(spell_id)
    {
        return Some(*node);
    }
    let spell_id_i32 = i32::try_from(spell_id).ok()?;
    let effects = hub
        .catalogs
        .spell_store()?
        .effect_rows_for_exact_difficulty(spell_id_i32, 0)?;
    for effect in effects {
        if matches!(effect.effect, SPELL_EFFECT_SKILL | SPELL_EFFECT_SKILL_STEP) {
            let skill = u16::try_from(effect.effect_misc_value_1).ok()?;
            let step = u16::try_from(effect.effect_base_points).ok()?;
            if skill > 0 && step > 0 {
                return Some(SpellLearnSkillNodeLikeCpp {
                    skill,
                    step,
                    value: 0,
                    maxvalue: 0,
                });
            }
        }
    }
    None
}

/// Apply C++ `Player::AddSpell`'s `SpellLearnSkillNode` / `Spell::EffectSkill`
/// (`Player.cpp:3034-3081`, `SpellEffects.cpp:4572-4603`) and publish
/// `ActivePlayerData::Skill` so `WowClassic.exe`'s `TradeSkillFrame` finds the
/// skill line instead of indexing `SkillRank[0xFFFFFFFF]` (`0x141b30ff9`).
fn apply_gm_learn_skill_like_cpp<H: SpellbookHostLikeCpp>(host: &mut H, spell_id: u32) -> bool {
    let Some(node) = resolve_gm_learn_skill_node_like_cpp(host, spell_id) else {
        return false;
    };
    let (value, max_value, step) = {
        let hub = host.hub_ref();
        let Some(current_value) = hub.resolved_player_skill_value_like_cpp(node.skill) else {
            return false;
        };
        let Some(current_max) = hub.resolved_player_skill_max_value_like_cpp(node.skill) else {
            return false;
        };
        let mut value = current_value.max(node.value);
        let mut new_max = node.maxvalue;
        if new_max == 0 {
            if let (Some(skills), Some(lines), Some(tiers)) = (
                hub.catalogs.skill_store(),
                hub.catalogs.skill_line_store(),
                hub.catalogs.skill_tiers_store(),
            ) && let Some(rc_info) = skills.skill_race_class_info_like_cpp(
                node.skill,
                hub.player_race_like_cpp(),
                hub.player_class_like_cpp(),
            ) {
                match skills.skill_range_type_like_cpp(rc_info, lines, tiers) {
                    SkillRangeTypeLikeCpp::Language => {
                        value = 300;
                        new_max = 300;
                    }
                    SkillRangeTypeLikeCpp::Level => {
                        new_max = hub.max_skill_value_for_level_like_cpp();
                    }
                    SkillRangeTypeLikeCpp::Mono => new_max = 1,
                    SkillRangeTypeLikeCpp::Rank => {
                        if let Some(tier) = u32::try_from(rc_info.skill_tier_id)
                            .ok()
                            .and_then(|id| tiers.get_skill_tier_like_cpp(id))
                        {
                            new_max = tier
                                .get_value_for_tier_index_like_cpp(u32::from(
                                    node.step.saturating_sub(1),
                                ))
                                .try_into()
                                .unwrap_or(u16::MAX);
                        }
                    }
                    SkillRangeTypeLikeCpp::None => {}
                }
                if rc_info.flags & SKILL_FLAG_ALWAYS_MAX_VALUE_LIKE_CPP != 0 {
                    value = new_max;
                }
            }
            if new_max == 0 && node.step > 0 {
                new_max = node.step.saturating_mul(75);
            }
        }
        let max_value = current_max.max(new_max);
        if max_value == 0 {
            return false;
        }
        let step = hub
            .resolved_player_skill_records_like_cpp()
            .and_then(|r| r.get(&node.skill).map(|s| s.step))
            .unwrap_or(0)
            .max(node.step);
        (value.max(1), max_value, step)
    };
    host.hub_mut()
        .set_represented_player_skill_like_cpp(node.skill, step, value, max_value);
    host.hub_ref()
        .send_complete_player_skill_values_update_like_cpp();
    true
}

pub(super) fn handle_learn<H: SpellbookHostLikeCpp>(host: &mut H, args: &str) -> String {
    let tokens = tokenize_gm_args_like_cpp(args);
    let Some(spell_id) = tokens
        .first()
        .and_then(|tok| parse_id_or_hyperlink_like_cpp(tok, "spell"))
    else {
        return "Syntax: .learn <spell_id|link>".to_string();
    };
    let Ok(spell_id_i32) = i32::try_from(spell_id) else {
        return format!("Spell {spell_id} is out of range.");
    };
    if host.hub_ref().catalogs.spell_store().is_some_and(|store| {
        store.get(spell_id_i32).is_none()
            && !store.contains_spell_info_any_difficulty_like_cpp(spell_id)
    }) {
        return format!("Spell {spell_id} does not exist.");
    }
    let was_rows_complete = host
        .core()
        .with_owned_player_like_cpp(|p| p.spell_runtime_like_cpp().rows_complete_like_cpp())
        .unwrap_or(false);
    let existing_rows = was_rows_complete
        .then(|| {
            host.core()
                .with_owned_player_like_cpp(|p| p.spell_runtime_like_cpp().rows_like_cpp().clone())
        })
        .flatten();
    learn_dependent_known_spell_like_cpp(host, spell_id_i32);
    if let Some(mut rows) = existing_rows {
        rows.entry(spell_id_i32)
            .and_modify(|row| {
                row.active = true;
                row.disabled = false;
                if row.state == PlayerSpellLoadState::Removed {
                    row.state = PlayerSpellLoadState::Changed;
                }
            })
            .or_insert(PlayerKnownSpellRecord {
                spell_id: spell_id_i32,
                state: PlayerSpellLoadState::New,
                active: true,
                disabled: false,
                favorite: false,
                dependent: false,
            });
        let _ = host.mutate_player_spell_runtime_like_cpp(|runtime| {
            runtime.replace_rows_like_cpp(rows, true);
        });
    }
    let _ = apply_gm_learn_skill_like_cpp(host, spell_id);
    host.core()
        .send_packet(&wow_packet::packets::trainer::LearnedSpells::single(
            spell_id_i32,
        ));
    format!("Learned spell {spell_id}.")
}

pub(super) fn handle_unlearn<H: SpellbookHostLikeCpp>(host: &mut H, args: &str) -> String {
    let tokens = tokenize_gm_args_like_cpp(args);
    let Some(spell_id) = tokens
        .first()
        .and_then(|tok| parse_id_or_hyperlink_like_cpp(tok, "spell"))
    else {
        return "Syntax: .unlearn <spell_id|link>".to_string();
    };
    let Ok(spell_id_i32) = i32::try_from(spell_id) else {
        return format!("Spell {spell_id} is out of range.");
    };
    let skills_before = host.hub_ref().resolved_player_skill_records_like_cpp();
    remove_known_spell_like_cpp(host, spell_id_i32);
    if host.hub_ref().resolved_player_skill_records_like_cpp() != skills_before {
        host.hub_ref()
            .send_complete_player_skill_values_update_like_cpp();
    }
    format!("Unlearned spell {spell_id}.")
}
