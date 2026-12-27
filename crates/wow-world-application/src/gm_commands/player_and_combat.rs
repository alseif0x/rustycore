// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Player progression, vitals, inventory, spell/aura, quest, combat, and cheat
//! GM commands (`cs_modify.cpp`, `cs_learn.cpp`, `cs_misc.cpp`, `cs_quest.cpp`, `cs_cheat.cpp`).

use wow_constants::{InventoryResult, PowerType};
use wow_core::ObjectGuid;
use wow_entities::{
    PlayerDeathOperationContext, PlayerKnownSpellRecord, PlayerQuestStatusRecord,
    PlayerSpellLoadState,
};
use wow_packet::ServerPacket;
use wow_packet::packets::combat::PowerUpdate;
use wow_packet::packets::misc::LevelUpInfo;
use wow_packet::packets::quest::QuestUpdateComplete;
use wow_packet::packets::spell::ClearCooldowns;
use wow_packet::packets::update::{ObjectDataValuesUpdate, UpdateObject};
use wow_world_core::session::AFLAG_NOCASTER_LIKE_CPP;
use wow_world_core::session::movement_protocol::UnitMoveTypeLikeCpp;
use wow_world_entities::{CombatSessionHostLikeCpp, CorpseHostLikeCpp, resurrect_player_like_cpp};
use wow_world_inventory::{
    ItemSessionHostLikeCpp, VendorSessionHostLikeCpp, stage_player_money_change_like_cpp,
};
use wow_world_lifecycle::PlayerMoneyCommitCancellationFenceLikeCpp;
use wow_world_quest::{QuestItemStorageHostLikeCpp, QuestSessionHostLikeCpp};
use wow_world_social::command_parser::{parse_id_or_hyperlink_like_cpp, tokenize_gm_args_like_cpp};
use wow_world_spell::{
    AuraHostLikeCpp, PlayerCastHostLikeCpp, SpellStateHostLikeCpp, SpellbookHostLikeCpp,
    TalentHostLikeCpp, learn_dependent_known_spell_like_cpp, remove_known_spell_like_cpp,
    remove_represented_auras_due_to_spell_like_cpp, unit_owned_apply_aura_effect_mask_like_cpp,
};

use super::{GmCommandCatalogsLikeCpp, parse_optional_bool_toggle};
use crate::player_items_session::session_aura_application_cx_like_cpp;
use crate::{
    CreatureDamageHostLikeCpp, LoadedItemModsHostLikeCpp, PetReagentReturnOutcome,
    TrainerSessionHostLikeCpp, apply_damage_from_caster_like_cpp,
    apply_player_damage_with_native_death_like_cpp, return_pet_reagent_like_cpp,
};

const MAX_MONEY_AMOUNT_LIKE_CPP: u64 = 99_999_999_999;
const QUEST_STATUS_INCOMPLETE_LIKE_CPP: u8 = 3;
const QUEST_STATUS_COMPLETE_LIKE_CPP: u8 = 1;
const QUEST_LOG_STATE_COMPLETE_FLAG_LIKE_CPP: u32 = 0x0000_0001;

pub(super) fn handle_levelup<
    H: wow_world_core::session::SessionHubHostLikeCpp + TalentHostLikeCpp,
>(
    host: &mut H,
    args: &str,
) -> String {
    let delta: i32 = match args.trim() {
        "" => 1,
        raw => match raw.parse::<i32>() {
            Ok(v) if v != 0 => v,
            _ => return "Syntax: .levelup [delta]".to_string(),
        },
    };
    let max_level = host
        .hub_ref()
        .config
        .max_player_level_config_like_cpp
        .clamp(1, 255) as i32;
    let old_level = i32::from(host.hub_ref().player_level_like_cpp());
    let new_level = (old_level + delta).clamp(1, max_level) as u8;
    let next_level_xp = host
        .hub_ref()
        .resolved_player_xp_for_level_like_cpp(new_level)
        .unwrap_or(0);

    let Some((guid, map_id)) = host.core().with_owned_player_mut_like_cpp(|player| {
        player.unit_mut().set_level(new_level);
        player.set_xp(0);
        player.set_next_level_xp(next_level_xp as i32);
        (player.guid(), player.unit().world().map_id() as u16)
    }) else {
        return "Player state unavailable.".to_string();
    };

    host.refresh_represented_talent_points_like_cpp();
    host.core().send_packet_realm(&LevelUpInfo {
        level: i32::from(new_level),
        health_delta: 0,
        power_delta: [0; 10],
        stat_delta: [0; 5],
        num_new_talents: 0,
    });
    let mut values = wow_packet::packets::update::UnitDataValuesDeltaUpdate::default();
    values.unit_data_mask[0] = (1 << 0) | (1 << 24);
    values.level = i32::from(new_level);
    let bytes = UpdateObject::unit_values_update(guid, map_id, values).to_bytes();
    host.core().send_raw_packet(&bytes);
    host.hub_ref()
        .broadcast_to_movement_set_like_cpp(bytes, false);

    format!("Level changed from {old_level} to {new_level}.")
}

pub(super) fn handle_modify_money<H: VendorSessionHostLikeCpp>(host: &mut H, args: &str) -> String {
    let Ok(delta) = args.trim().parse::<i64>() else {
        return "Syntax: .modify money <copper_delta>".to_string();
    };
    let Some(old_money) = host
        .core()
        .with_owned_player_like_cpp(|player| player.active_data().coinage)
    else {
        return "Player state unavailable.".to_string();
    };
    let new_money = if delta >= 0 {
        old_money
            .saturating_add(delta as u64)
            .min(MAX_MONEY_AMOUNT_LIKE_CPP)
    } else {
        old_money.saturating_sub(delta.unsigned_abs())
    };
    if !stage_player_money_change_like_cpp(host, old_money, new_money) {
        return "Failed to update player money.".to_string();
    }
    format!("Money changed from {old_money} to {new_money} copper.")
}

pub(super) fn handle_modify_hp<H: wow_world_core::session::SessionHubHostLikeCpp>(
    host: &mut H,
    args: &str,
) -> String {
    let Ok(hp) = args.trim().parse::<u64>() else {
        return "Syntax: .modify hp <amount>".to_string();
    };
    if hp == 0 {
        return "HP value must be > 0.".to_string();
    }
    let Some((guid, map_id)) = host.core().with_owned_player_mut_like_cpp(|player| {
        player.unit_mut().set_max_health(hp);
        player.unit_mut().set_health(hp);
        (player.guid(), player.unit().world().map_id() as u16)
    }) else {
        return "Player state unavailable.".to_string();
    };
    let mut values = wow_packet::packets::update::UnitDataValuesDeltaUpdate::default();
    values.unit_data_mask[0] = (1 << 0) | (1 << 17) | (1 << 18);
    values.health = hp as i64;
    values.max_health = hp as i64;
    let bytes = UpdateObject::unit_values_update(guid, map_id, values).to_bytes();
    host.core().send_raw_packet(&bytes);
    host.hub_ref()
        .broadcast_to_movement_set_like_cpp(bytes, false);
    format!("Health set to {hp}/{hp}.")
}

pub(super) fn handle_modify_power<H: wow_world_core::session::SessionHubHostLikeCpp>(
    host: &mut H,
    power_type: PowerType,
    scale: u32,
    args: &str,
) -> String {
    let Ok(raw_value) = args.trim().parse::<u32>() else {
        return format!("Syntax: .modify {power_type:?} <amount>");
    };
    let value = i32::try_from(raw_value.saturating_mul(scale)).unwrap_or(i32::MAX);
    let Some((guid, applied)) = host.core().with_owned_player_mut_like_cpp(|player| {
        let unit = player.unit_mut();
        if power_type == PowerType::Mana && value > unit.get_max_power(power_type) {
            unit.set_max_power(power_type, value);
        }
        let max_val = unit.get_max_power(power_type);
        let final_val = if max_val > 0 {
            value.min(max_val)
        } else {
            value
        };
        unit.set_power(power_type, final_val);
        (player.guid(), final_val)
    }) else {
        return "Player state unavailable.".to_string();
    };
    host.core().send_packet_realm(&PowerUpdate {
        guid,
        powers: vec![(applied, power_type as u8)],
    });
    format!("{power_type:?} set to {applied}.")
}

pub(super) fn handle_modify_speed<H: wow_world_core::session::SessionHubHostLikeCpp>(
    host: &mut H,
    args: &str,
) -> String {
    let Ok(rate) = args.trim().parse::<f32>() else {
        return "Syntax: .modify speed <rate> (0.1-50.0)".to_string();
    };
    if !rate.is_finite() || !(0.1..=50.0).contains(&rate) {
        return "Speed multiplier must be between 0.1 and 50.0.".to_string();
    }
    for move_type in [
        UnitMoveTypeLikeCpp::Run,
        UnitMoveTypeLikeCpp::RunBack,
        UnitMoveTypeLikeCpp::Swim,
        UnitMoveTypeLikeCpp::Flight,
    ] {
        host.hub_mut()
            .set_player_movement_speed_rate_and_notify_like_cpp(move_type, rate);
    }
    format!("Speed multiplier set to {rate:.2}x.")
}

pub(super) fn handle_modify_scale<H: wow_world_core::session::SessionHubHostLikeCpp>(
    host: &mut H,
    args: &str,
) -> String {
    let Ok(scale) = args.trim().parse::<f32>() else {
        return "Syntax: .modify scale <scale> (0.1-10.0)".to_string();
    };
    if !scale.is_finite() || !(0.1..=10.0).contains(&scale) {
        return "Scale must be between 0.1 and 10.0.".to_string();
    }
    let Some((guid, map_id)) = host.core().with_owned_player_mut_like_cpp(|player| {
        player.unit_mut().world_mut().object_mut().set_scale(scale);
        (player.guid(), player.unit().world().map_id() as u16)
    }) else {
        return "Player state unavailable.".to_string();
    };
    let bytes = UpdateObject::object_values_update(
        guid,
        map_id,
        ObjectDataValuesUpdate {
            changed_object_type_mask: 0x01,
            object_data_mask: 0x01 | (1 << 3),
            entry_id: 0,
            dynamic_flags: 0,
            scale,
        },
    )
    .to_bytes();
    host.core().send_raw_packet(&bytes);
    host.hub_ref()
        .broadcast_to_movement_set_like_cpp(bytes, false);
    format!("Scale set to {scale:.2}.")
}

pub(super) async fn handle_additem<H>(
    host: &mut H,
    catalogs: GmCommandCatalogsLikeCpp<'_>,
    args: &str,
) -> String
where
    H: QuestItemStorageHostLikeCpp
        + TrainerSessionHostLikeCpp
        + PlayerCastHostLikeCpp
        + VendorSessionHostLikeCpp,
{
    let tokens = tokenize_gm_args_like_cpp(args);
    let Some(item_id) = tokens
        .first()
        .and_then(|tok| parse_id_or_hyperlink_like_cpp(tok, "item"))
    else {
        return "Syntax: .additem <item_id|link> [count]".to_string();
    };
    let count: u32 = match tokens.get(1) {
        Some(raw) => match raw.parse::<u32>() {
            Ok(c) if c > 0 => c,
            _ => return "Item count must be a positive integer.".to_string(),
        },
        None => 1,
    };
    if host
        .hub_ref()
        .catalogs
        .item_template_flags(item_id)
        .is_none()
    {
        return format!("Item {item_id} does not exist.");
    }
    let tracker = QuestSessionHostLikeCpp::lifecycle(host)
        .durable_loot_money_persistence_tracker_like_cpp()
        .clone();
    let mut fence = PlayerMoneyCommitCancellationFenceLikeCpp::new_disarmed_like_cpp(tracker);
    match return_pet_reagent_like_cpp(
        host,
        &mut fence,
        catalogs.item_guid_generator,
        catalogs.creature_spawns,
        item_id,
        count,
    )
    .await
    {
        Ok(PetReagentReturnOutcome::Stored(_))
        | Ok(PetReagentReturnOutcome::BoundQuestObjective) => {
            format!("Added {count}x item {item_id}.")
        }
        Ok(PetReagentReturnOutcome::InventoryRejected(InventoryResult::InvFull)) => {
            "Inventory is full.".to_string()
        }
        Ok(PetReagentReturnOutcome::InventoryRejected(reason)) => {
            format!("Could not add item {item_id} ({reason:?}).")
        }
        Ok(PetReagentReturnOutcome::Empty) => "Item count must be > 0.".to_string(),
        Err(reason) => format!("Failed to add item {item_id}: {reason}"),
    }
}

pub(super) fn handle_learn<H: SpellbookHostLikeCpp + SpellStateHostLikeCpp + AuraHostLikeCpp>(
    host: &mut H,
    args: &str,
) -> String {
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
    host.core()
        .send_packet(&wow_packet::packets::trainer::LearnedSpells::single(
            spell_id_i32,
        ));
    format!("Learned spell {spell_id}.")
}

pub(super) fn handle_unlearn<H: SpellbookHostLikeCpp + SpellStateHostLikeCpp + AuraHostLikeCpp>(
    host: &mut H,
    args: &str,
) -> String {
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
    remove_known_spell_like_cpp(host, spell_id_i32);
    format!("Unlearned spell {spell_id}.")
}

pub(super) fn handle_aura<H: CreatureDamageHostLikeCpp + LoadedItemModsHostLikeCpp>(
    host: &mut H,
    args: &str,
) -> String {
    let tokens = tokenize_gm_args_like_cpp(args);
    let Some(spell_id) = tokens
        .first()
        .and_then(|tok| parse_id_or_hyperlink_like_cpp(tok, "spell"))
    else {
        return "Syntax: .aura <spell_id|link>".to_string();
    };
    let Ok(spell_id_i32) = i32::try_from(spell_id) else {
        return format!("Spell {spell_id} is out of range.");
    };
    let Some(player_guid) = host.core().player_guid() else {
        return "Player state unavailable.".to_string();
    };
    let effect_mask = host
        .hub_ref()
        .catalogs
        .spell_store()
        .and_then(|s| s.get(spell_id_i32))
        .map(unit_owned_apply_aura_effect_mask_like_cpp)
        .unwrap_or(0x0000_0001)
        .max(0x0000_0001);
    let flags = AFLAG_NOCASTER_LIKE_CPP | 0x0000_0100 | 0x0000_0200;
    if session_aura_application_cx_like_cpp(host)
        .apply_aura_with_effect_mask_like_cpp(spell_id_i32, player_guid, 0, flags, effect_mask)
        .is_err()
    {
        let level = host.hub_ref().player_level_like_cpp();
        let applied_slot = host.core().with_owned_player_mut_like_cpp(|player| {
            let auras = &mut player.unit_mut().subsystems_mut().auras;
            let slot = (0u8..64)
                .find(|s| !auras.runtime_applications_like_cpp().contains_key(s))
                .unwrap_or(0);
            auras.insert_runtime_application_like_cpp(wow_entities::AuraApplicationLikeCpp {
                spell_id: spell_id_i32,
                difficulty_id: 0,
                caster_guid: player_guid,
                slot,
                duration_total: -1,
                duration_remaining: -1,
                stack_count: 1,
                aura_flags: flags,
                effect_mask,
                aura_interrupt_flags: 0,
                aura_interrupt_flags2: 0,
                represented_effect: None,
                represented_amount: 0,
                represented_effect_amounts: Vec::new(),
                represented_misc_value: None,
                represented_multiplier: 1.0,
                applied_at: std::time::Instant::now(),
            });
            (slot, level)
        });
        if applied_slot.is_none() {
            return format!("Failed to apply aura {spell_id}.");
        }
    }
    format!("Applied aura {spell_id}.")
}

fn remove_spell_aura_with_runtime_fallback<H: AuraHostLikeCpp + SpellStateHostLikeCpp>(
    host: &mut H,
    spell_id: i32,
) -> usize {
    let removed = remove_represented_auras_due_to_spell_like_cpp(host, spell_id);
    let extra = host
        .core()
        .with_owned_player_mut_like_cpp(|player| {
            let auras = &mut player.unit_mut().subsystems_mut().auras;
            let leftover: Vec<u8> = auras
                .runtime_applications_like_cpp()
                .iter()
                .filter_map(|(&slot, app)| (app.spell_id == spell_id).then_some(slot))
                .collect();
            let count = leftover.len();
            for slot in leftover {
                let _ = auras.remove_runtime_application_like_cpp(slot);
            }
            if count > 0
                && let Ok(sid_u32) = u32::try_from(spell_id)
            {
                auras.applied_auras.retain(|a| a.spell_id != sid_u32);
                auras.owned_auras.retain(|a| a.spell_id != sid_u32);
            }
            count
        })
        .unwrap_or(0);
    removed.max(extra)
}

pub(super) fn handle_unaura<H: AuraHostLikeCpp + SpellStateHostLikeCpp>(
    host: &mut H,
    args: &str,
) -> String {
    let trimmed = args.trim();
    if trimmed.is_empty() {
        return "Syntax: .unaura <spell_id|link|all>".to_string();
    }
    if trimmed.eq_ignore_ascii_case("all") {
        let mut spell_ids: Vec<i32> = host
            .core()
            .with_owned_player_like_cpp(|player| {
                player
                    .unit()
                    .subsystems()
                    .auras
                    .runtime_applications_like_cpp()
                    .values()
                    .map(|a| a.spell_id)
                    .collect()
            })
            .unwrap_or_default();
        spell_ids.sort_unstable();
        spell_ids.dedup();
        let mut removed = 0_usize;
        for spell_id in spell_ids {
            removed += remove_spell_aura_with_runtime_fallback(host, spell_id);
        }
        return format!("Removed {removed} aura(s).");
    }
    let tokens = tokenize_gm_args_like_cpp(trimmed);
    let Some(spell_id) = tokens
        .first()
        .and_then(|tok| parse_id_or_hyperlink_like_cpp(tok, "spell"))
    else {
        return "Syntax: .unaura <spell_id|link|all>".to_string();
    };
    let Ok(spell_id_i32) = i32::try_from(spell_id) else {
        return format!("Spell {spell_id} is out of range.");
    };
    let removed = remove_spell_aura_with_runtime_fallback(host, spell_id_i32);
    format!("Removed {removed} aura(s) for spell {spell_id}.")
}

pub(super) fn handle_cooldown<H: SpellStateHostLikeCpp>(host: &mut H, args: &str) -> String {
    let trimmed = args.trim();
    if trimmed.is_empty() {
        let cleared_ids: Vec<i32> = host
            .core()
            .with_owned_player_mut_like_cpp(|player| {
                let mut ids: Vec<i32> = player
                    .gameplay_state()
                    .spell_cooldowns
                    .iter()
                    .map(|cd| cd.spell_id as i32)
                    .collect();
                for &sid in player.unit().subsystems().spells.history.cooldowns.keys() {
                    if !ids.contains(&(sid as i32)) {
                        ids.push(sid as i32);
                    }
                }
                player.gameplay_state_mut().spell_cooldowns.clear();
                player
                    .unit_mut()
                    .subsystems_mut()
                    .spells
                    .history
                    .reset_all_cooldowns();
                ids
            })
            .unwrap_or_default();
        if !cleared_ids.is_empty() {
            host.core().send_packet(&ClearCooldowns {
                spell_ids: cleared_ids,
                is_pet: false,
            });
        }
        return "All spell cooldowns cleared.".to_string();
    }
    let tokens = tokenize_gm_args_like_cpp(trimmed);
    let Some(spell_id) = tokens
        .first()
        .and_then(|tok| parse_id_or_hyperlink_like_cpp(tok, "spell"))
    else {
        return "Syntax: .cooldown [spell_id|link]".to_string();
    };
    let _ = host.core().with_owned_player_mut_like_cpp(|player| {
        player
            .gameplay_state_mut()
            .spell_cooldowns
            .retain(|cd| cd.spell_id != spell_id);
        let _ = player
            .unit_mut()
            .subsystems_mut()
            .spells
            .history
            .clear_cooldown(spell_id);
    });
    host.core().send_packet(&ClearCooldowns {
        spell_ids: vec![spell_id as i32],
        is_pet: false,
    });
    format!("Cleared cooldown for spell {spell_id}.")
}

pub(super) fn handle_quest_add<H: QuestSessionHostLikeCpp>(host: &mut H, args: &str) -> String {
    let tokens = tokenize_gm_args_like_cpp(args);
    let Some(quest_id) = tokens
        .first()
        .and_then(|tok| parse_id_or_hyperlink_like_cpp(tok, "quest"))
    else {
        return "Syntax: .quest add <quest_id|link>".to_string();
    };
    if host
        .hub_ref()
        .catalogs
        .quests
        .store
        .as_ref()
        .is_some_and(|store| store.get(quest_id).is_none())
    {
        return format!("Quest {quest_id} does not exist.");
    }
    let Some(slot) = wow_world_quest::first_free_quest_slot_like_cpp(host) else {
        return "Quest log is full.".to_string();
    };
    let status = PlayerQuestStatusRecord {
        quest_id,
        status: QUEST_STATUS_INCOMPLETE_LIKE_CPP,
        slot,
        explored: false,
        accept_time_secs: 0,
        end_time_secs: 0,
        objective_counts: Vec::new(),
    };
    let added = host
        .core()
        .with_owned_player_mut_like_cpp(|player| {
            if player
                .gameplay_state()
                .quests
                .status_like_cpp(quest_id)
                .is_some()
            {
                return false;
            }
            player
                .gameplay_state_mut()
                .quests
                .insert_status_like_cpp(quest_id, status);
            let _ = player.set_quest_slot_like_cpp(slot, quest_id);
            true
        })
        .unwrap_or(false);
    if added {
        format!("Added quest {quest_id} (slot {slot}).")
    } else {
        format!("Quest {quest_id} is already in your quest log.")
    }
}

pub(super) fn handle_quest_complete<H: QuestSessionHostLikeCpp>(
    host: &mut H,
    args: &str,
) -> String {
    let tokens = tokenize_gm_args_like_cpp(args);
    let Some(quest_id) = tokens
        .first()
        .and_then(|tok| parse_id_or_hyperlink_like_cpp(tok, "quest"))
    else {
        return "Syntax: .quest complete <quest_id|link>".to_string();
    };
    let completed = host
        .core()
        .with_owned_player_mut_like_cpp(|player| {
            let slot = player
                .gameplay_state()
                .quests
                .status_like_cpp(quest_id)?
                .slot;
            player.gameplay_state_mut().quests.set_status_like_cpp(
                quest_id,
                QUEST_STATUS_COMPLETE_LIKE_CPP,
                true,
            );
            let _ =
                player.set_quest_slot_state_like_cpp(slot, QUEST_LOG_STATE_COMPLETE_FLAG_LIKE_CPP);
            Some(())
        })
        .flatten()
        .is_some();
    if completed {
        host.core()
            .send_packet_realm(&QuestUpdateComplete { quest_id });
        format!("Completed quest {quest_id}.")
    } else {
        format!("Quest {quest_id} is not active in your quest log.")
    }
}

pub(super) fn handle_quest_remove<H: QuestSessionHostLikeCpp>(host: &mut H, args: &str) -> String {
    let tokens = tokenize_gm_args_like_cpp(args);
    let Some(quest_id) = tokens
        .first()
        .and_then(|tok| parse_id_or_hyperlink_like_cpp(tok, "quest"))
    else {
        return "Syntax: .quest remove <quest_id|link>".to_string();
    };
    let removed = host
        .core()
        .with_owned_player_mut_like_cpp(|player| {
            let slot = player
                .gameplay_state()
                .quests
                .status_like_cpp(quest_id)
                .map(|s| s.slot);
            let was_present = player
                .gameplay_state_mut()
                .quests
                .remove_status_like_cpp(quest_id)
                .is_some();
            if let Some(s) = slot {
                let _ = player.set_quest_slot_like_cpp(s, 0);
            }
            was_present
        })
        .unwrap_or(false);
    if removed {
        format!("Removed quest {quest_id}.")
    } else {
        format!("Quest {quest_id} was not in your quest log.")
    }
}

pub(super) async fn handle_revive<H: CorpseHostLikeCpp>(
    host: &mut H,
    catalogs: GmCommandCatalogsLikeCpp<'_>,
) -> String {
    if host.hub_ref().resolved_player_is_alive_like_cpp() == Some(true) {
        return "You are already alive.".to_string();
    }
    match resurrect_player_like_cpp(host, catalogs.resurrection, 1.0, false).await {
        Ok(()) => "Resurrected at full health.".to_string(),
        Err(reason) => format!("Failed to revive: {reason}"),
    }
}

pub(super) async fn handle_die<H>(host: &mut H, catalogs: GmCommandCatalogsLikeCpp<'_>) -> String
where
    H: PlayerCastHostLikeCpp
        + QuestItemStorageHostLikeCpp
        + ItemSessionHostLikeCpp
        + CorpseHostLikeCpp
        + CombatSessionHostLikeCpp
        + CreatureDamageHostLikeCpp
        + TrainerSessionHostLikeCpp,
{
    let Some((self_guid, target_guid, self_hp)) =
        host.core().with_owned_player_like_cpp(|player| {
            (
                player.guid(),
                player.unit().data().target,
                player.unit().data().health,
            )
        })
    else {
        return "Player state unavailable.".to_string();
    };

    if !target_guid.is_empty() && target_guid.is_any_type_creature() {
        let _ = apply_damage_from_caster_like_cpp(
            host,
            catalogs.item_guid_generator,
            None,
            self_guid,
            target_guid,
            u32::MAX / 2,
            ObjectGuid::EMPTY,
            0,
        )
        .await;
        return format!("Killed target creature {}.", target_guid.counter());
    }

    // `.die` on self bypasses god-mode cheat per C++ `Unit::Kill`.
    let prev_god = host
        .core()
        .with_owned_player_mut_like_cpp(|player| {
            let prev = player.gameplay_state().gm_cheats.god;
            player.gameplay_state_mut().gm_cheats.god = false;
            prev
        })
        .unwrap_or(false);
    let damage = u32::try_from(self_hp).unwrap_or(u32::MAX).max(1);
    let res = apply_player_damage_with_native_death_like_cpp(
        host,
        damage,
        PlayerDeathOperationContext::new(self_guid, false),
        catalogs.creature_spawns,
        catalogs.item_guid_generator,
    )
    .await;
    if prev_god {
        let _ = host.core().with_owned_player_mut_like_cpp(|player| {
            player.gameplay_state_mut().gm_cheats.god = true;
        });
    }
    match res {
        Ok(_) => "Killed self.".to_string(),
        Err(reason) => format!("Failed to kill self: {reason}"),
    }
}

pub(super) async fn handle_damage<H>(
    host: &mut H,
    catalogs: GmCommandCatalogsLikeCpp<'_>,
    args: &str,
) -> String
where
    H: PlayerCastHostLikeCpp
        + QuestItemStorageHostLikeCpp
        + ItemSessionHostLikeCpp
        + CorpseHostLikeCpp
        + CombatSessionHostLikeCpp
        + CreatureDamageHostLikeCpp
        + TrainerSessionHostLikeCpp,
{
    let Ok(amount) = args.trim().parse::<u32>() else {
        return "Syntax: .damage <amount>".to_string();
    };
    if amount == 0 {
        return "Damage amount must be > 0.".to_string();
    }
    let Some((self_guid, target_guid)) = host
        .core()
        .with_owned_player_like_cpp(|player| (player.guid(), player.unit().data().target))
    else {
        return "Player state unavailable.".to_string();
    };
    if !target_guid.is_empty() && target_guid.is_any_type_creature() {
        let _ = apply_damage_from_caster_like_cpp(
            host,
            catalogs.item_guid_generator,
            None,
            self_guid,
            target_guid,
            amount,
            ObjectGuid::EMPTY,
            0,
        )
        .await;
        return format!(
            "Dealt {amount} damage to creature {}.",
            target_guid.counter()
        );
    }
    match apply_player_damage_with_native_death_like_cpp(
        host,
        amount,
        PlayerDeathOperationContext::new(self_guid, false),
        catalogs.creature_spawns,
        catalogs.item_guid_generator,
    )
    .await
    {
        Ok(result) => format!(
            "Dealt {} damage to self (HP: {}/{}).",
            result.applied_damage, result.health_after, result.max_health
        ),
        Err(reason) => format!("Failed to deal damage: {reason}"),
    }
}

pub(super) fn handle_cheat_toggle<H: wow_world_core::session::SessionHubHostLikeCpp>(
    host: &mut H,
    kind: &str,
    args: &str,
) -> String {
    let desired = match parse_optional_bool_toggle(args) {
        Ok(v) => v,
        Err(msg) => return msg.to_string(),
    };
    let Some(now_on) = host.core().with_owned_player_mut_like_cpp(|player| {
        let cheats = &mut player.gameplay_state_mut().gm_cheats;
        let slot = match kind {
            "god" => &mut cheats.god,
            "casttime" => &mut cheats.casttime,
            "cooldown" => &mut cheats.cooldown,
            "power" => &mut cheats.power,
            "taxi" => &mut cheats.taxi,
            "waterwalk" => &mut cheats.waterwalk,
            _ => return false,
        };
        *slot = desired.unwrap_or(!*slot);
        *slot
    }) else {
        return "Player state unavailable.".to_string();
    };
    if kind == "waterwalk" {
        let _ = host.hub_mut().set_player_water_walking(now_on);
    }
    format!(
        "Cheat '{kind}' is now {}.",
        if now_on { "ON" } else { "OFF" }
    )
}

pub(super) fn handle_cheat_status<H: wow_world_core::session::SessionHubHostLikeCpp>(
    host: &H,
) -> String {
    let Some(c) = host
        .core()
        .with_owned_player_like_cpp(|player| player.gameplay_state().gm_cheats)
    else {
        return "Player state unavailable.".to_string();
    };
    let on_off = |b: bool| if b { "ON" } else { "OFF" };
    format!(
        "GM Cheats: god={} casttime={} cooldown={} power={} taxi={} waterwalk={} fly={} visible={}",
        on_off(c.god),
        on_off(c.casttime),
        on_off(c.cooldown),
        on_off(c.power),
        on_off(c.taxi),
        on_off(c.waterwalk),
        on_off(c.gm_fly),
        on_off(c.gm_visible),
    )
}
