// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.145 C++ `WorldSession::HandlePlayerChoiceResponse` runtime
//! (`QuestHandler.cpp:790-849`, `Player.cpp:14582-14623`, `L2` / `L3` / `L20` / `#48`).
//!
//! Split into pre-XP (`validate` -> `OnPlayerChoiceResponse` -> `Title` -> `QuestPackage`
//! -> `Skill` -> `Honor` -> `Money`) and post-XP (`Items` -> `Currency` -> `Faction`)
//! stages so the outer session wrapper executes canonical `WorldSession::give_xp` in the
//! exact C++ `QuestHandler.cpp:815-847` order while keeping all `MapManager` locks short
//! and strictly outside callbacks and packet delivery.

use wow_constants::ItemUpdateState;
use wow_core::{ObjectGuid, ObjectGuidGenerator};
use wow_data::PlayerChoiceResponseRewardLikeCpp;
use wow_entities::{
    ACTIVE_PLAYER_DATA_BITS, ACTIVE_PLAYER_DATA_INV_SLOTS_FIRST_BIT,
    ACTIVE_PLAYER_DATA_INV_SLOTS_PARENT_BIT, ActivePlayerDataUpdate, ActivePlayerDataValues,
    INVENTORY_DEFAULT_SIZE, INVENTORY_SLOT_BAG_0, INVENTORY_SLOT_ITEM_END,
    INVENTORY_SLOT_ITEM_START, Item, Player, PlayerCurrency, PlayerCurrencyState,
    PlayerInventoryItem, PlayerValuesUpdate, TYPEID_ACTIVE_PLAYER, UpdateMask,
    plan_remove_currency_like_cpp,
};
use wow_packet::packets::character::TitleEarnedPkt;
use wow_packet::packets::item::{
    ItemBonuses, ItemInstance, ItemPushResult, ItemPushResultDisplayType,
};
use wow_packet::packets::misc::SetCurrency;
use wow_packet::packets::player_choice::ChoiceResponse;
use wow_packet::packets::update::{ItemCreateData, ItemEnchantmentValuesUpdate, UpdateObject};
use wow_world_core::session::{
    HubMut, PlayerChoiceResponseEventLikeCpp, currency_max_quantity_cpp,
    global_player_choice_registry_like_cpp, resolve_player_choice_store_like_cpp,
    set_faction_standing_packet_like_cpp,
};

use crate::QuestRewardCx;

/// Structured outcome of `WorldSession::HandlePlayerChoiceResponse` (`QuestHandler.cpp:790-849`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerChoiceResponseOutcomeLikeCpp {
    InvalidChoice {
        requested: i32,
        allowed: u32,
    },
    ChoiceNotFound(i32),
    InvalidResponse {
        choice_id: i32,
        response_identifier: i32,
    },
    Applied {
        choice_id: i32,
        response_id: i32,
        response_identifier: u16,
        script_callbacks_invoked: usize,
        rewarded_title: Option<u32>,
        rewarded_package_items: usize,
        rewarded_skill: Option<(u16, u16)>,
        rewarded_honor: u32,
        rewarded_money: u64,
        rewarded_xp: u32,
        rewarded_items: usize,
        rewarded_currencies: usize,
        rewarded_factions: usize,
    },
}

/// Intermediate state handed from pre-XP to post-XP execution across `WorldSession::give_xp`.
#[derive(Debug, Clone)]
pub struct PlayerChoiceResponseMidStageLikeCpp {
    pub choice_id: i32,
    pub response_id: i32,
    pub response_identifier: u16,
    pub script_callbacks_invoked: usize,
    pub rewarded_title: Option<u32>,
    pub rewarded_package_items: usize,
    pub rewarded_skill: Option<(u16, u16)>,
    pub rewarded_honor: u32,
    pub rewarded_money: u64,
    pub xp_to_grant: u32,
    pub remaining_reward: Option<PlayerChoiceResponseRewardLikeCpp>,
}

/// Stage 1 of C++ `WorldSession::HandlePlayerChoiceResponse` (`QuestHandler.cpp:790-829`):
/// validates `InteractionData.PlayerChoiceId`, resolves the choice and response, invokes
/// `ScriptMgr::OnPlayerChoiceResponse` outside `MapManager`, and applies `Title`,
/// `QuestPackage`, `Skill`, `Honor`, and `Money`.
pub fn apply_player_choice_response_pre_xp_like_cpp(
    hub: &mut HubMut<'_>,
    item_guid_generator: &ObjectGuidGenerator,
    response: &ChoiceResponse,
) -> Result<PlayerChoiceResponseMidStageLikeCpp, PlayerChoiceResponseOutcomeLikeCpp> {
    let allowed = hub
        .core
        .with_owned_player_like_cpp(|player| player.interaction_data_like_cpp().player_choice_id)
        .unwrap_or(0);
    let requested_u32 = u32::try_from(response.choice_id).ok().filter(|&id| id > 0);
    if allowed == 0 || requested_u32 != Some(allowed) {
        return Err(PlayerChoiceResponseOutcomeLikeCpp::InvalidChoice {
            requested: response.choice_id,
            allowed,
        });
    }

    let Some(store) = resolve_player_choice_store_like_cpp(hub.catalogs) else {
        return Err(PlayerChoiceResponseOutcomeLikeCpp::ChoiceNotFound(
            response.choice_id,
        ));
    };
    let Some(choice) = store.get_player_choice_like_cpp(response.choice_id) else {
        return Err(PlayerChoiceResponseOutcomeLikeCpp::ChoiceNotFound(
            response.choice_id,
        ));
    };
    let Some(identifier_u16) = u16::try_from(response.response_identifier).ok() else {
        return Err(PlayerChoiceResponseOutcomeLikeCpp::InvalidResponse {
            choice_id: response.choice_id,
            response_identifier: response.response_identifier,
        });
    };
    let Some(choice_response) = choice.get_response_by_identifier_like_cpp(identifier_u16) else {
        return Err(PlayerChoiceResponseOutcomeLikeCpp::InvalidResponse {
            choice_id: response.choice_id,
            response_identifier: response.response_identifier,
        });
    };

    let response_id = choice_response.response_id;
    let reward = choice_response.reward.clone();
    let player_guid = hub.core.player_guid().unwrap_or(ObjectGuid::EMPTY);

    // `ScriptMgr::OnPlayerChoiceResponse` (`QuestHandler.cpp:811`) strictly outside `MapManager`.
    let script_callbacks_invoked = global_player_choice_registry_like_cpp()
        .dispatch_response_like_cpp(&PlayerChoiceResponseEventLikeCpp {
            player_guid,
            choice_id: allowed,
            response_identifier: u32::from(identifier_u16),
            response_id,
            is_reroll: response.is_reroll,
        });

    let mut rewarded_title = None;
    let mut rewarded_package_items = 0usize;
    let mut rewarded_skill = None;
    let mut rewarded_honor = 0u32;
    let mut rewarded_money = 0u64;
    let mut xp_to_grant = 0u32;

    if let Some(ref rew) = reward {
        // 1. Title (`QuestHandler.cpp:815-816`, `sCharTitlesStore.LookupEntry(TitleId)` -> `MaskID`)
        if let Ok(title_id) = u32::try_from(rew.title_id)
            && title_id > 0
        {
            let resolved_mask_id = if let Some(titles) = hub.catalogs.char_titles_store.as_deref() {
                titles.mask_id_for_title_like_cpp(title_id)
            } else {
                Some(title_id)
            };
            if let Some(mask_id) = resolved_mask_id {
                let learned = hub
                    .core
                    .with_owned_player_mut_like_cpp(|player| {
                        if player.has_title_like_cpp(mask_id) {
                            false
                        } else {
                            player.learn_title_like_cpp(mask_id);
                            true
                        }
                    })
                    .unwrap_or(false);
                if learned {
                    hub.core.send_packet(&TitleEarnedPkt { index: mask_id });
                    rewarded_title = Some(mask_id);
                }
            }
        }

        // 2. QuestPackage (`QuestHandler.cpp:818-819`, `Player::RewardQuestPackage`)
        if let Ok(package_id) = u32::try_from(rew.package_id)
            && package_id > 0
        {
            rewarded_package_items = reward_quest_package_for_choice_like_cpp(
                hub,
                item_guid_generator,
                player_guid,
                package_id,
            );
        }

        // 3. Skill (`QuestHandler.cpp:821-822`)
        if let (Ok(skill_id), Ok(step)) = (
            u16::try_from(rew.skill_line_id),
            u16::try_from(rew.skill_point_count),
        ) && skill_id > 0
            && step > 0
        {
            let advanced = hub
                .core
                .with_owned_player_mut_like_cpp(|player| {
                    player.update_skill_pro_quest_reward_like_cpp(skill_id, step)
                })
                .flatten();
            if let Some(new_value) = advanced {
                if new_value > 0 {
                    let _ = hub
                        .shared()
                        .update_achievement_criteria_with_asset_like_cpp(
                            wow_world_core::session::CriteriaTypeLikeCpp::SkillRaised,
                            u32::from(skill_id),
                            u64::from(new_value),
                        );
                }
                rewarded_skill = Some((skill_id, step));
            }
        }

        // 4. Honor (`QuestHandler.cpp:824-825`)
        if rew.honor_point_count > 0 {
            let player_level = hub.shared().player_level_like_cpp();
            let applied = hub
                .core
                .with_owned_player_mut_like_cpp(|player| {
                    player.add_honor_xp_like_cpp(rew.honor_point_count, player_level)
                })
                .unwrap_or(false);
            if applied {
                rewarded_honor = rew.honor_point_count;
            }
        }

        // 5. Money (`QuestHandler.cpp:827-828`)
        if rew.money > 0
            && let Ok(delta) = i64::try_from(rew.money)
        {
            let applied = hub
                .core
                .with_owned_player_mut_like_cpp(|player| player.modify_money(delta))
                .unwrap_or(false);
            if applied {
                rewarded_money = rew.money;
            }
        }

        // 6. XP (`QuestHandler.cpp:830-831`) executed between Stage 1 and Stage 2.
        xp_to_grant = rew.xp;
    }

    Ok(PlayerChoiceResponseMidStageLikeCpp {
        choice_id: response.choice_id,
        response_id,
        response_identifier: identifier_u16,
        script_callbacks_invoked,
        rewarded_title,
        rewarded_package_items,
        rewarded_skill,
        rewarded_honor,
        rewarded_money,
        xp_to_grant,
        remaining_reward: reward,
    })
}

/// Stage 2 of C++ `WorldSession::HandlePlayerChoiceResponse` (`QuestHandler.cpp:833-848`):
/// runs strictly after `GiveXP`, granting `Items`, `Currency`, and `Faction` reputation.
pub fn apply_player_choice_response_post_xp_like_cpp(
    hub: &mut HubMut<'_>,
    item_guid_generator: &ObjectGuidGenerator,
    stage: PlayerChoiceResponseMidStageLikeCpp,
    xp_actually_granted: bool,
) -> PlayerChoiceResponseOutcomeLikeCpp {
    let player_guid = hub.core.player_guid().unwrap_or(ObjectGuid::EMPTY);
    let mut rewarded_items = 0usize;
    let mut rewarded_currencies = 0usize;
    let mut rewarded_factions = 0usize;

    if let Some(rew) = &stage.remaining_reward {
        // 7. Reward Items (`QuestHandler.cpp:833-841`)
        for item in &rew.items {
            if let Ok(qty) = u32::try_from(item.quantity)
                && qty > 0
                && grant_choice_item_in_backpack_like_cpp(
                    hub,
                    item_guid_generator,
                    player_guid,
                    item.id,
                    qty,
                    &item.bonus_list_ids,
                )
            {
                if item.id > 0 {
                    let _ = hub
                        .shared()
                        .update_achievement_criteria_with_asset_like_cpp(
                            wow_world_core::session::CriteriaTypeLikeCpp::AcquireItem,
                            item.id,
                            u64::from(qty),
                        );
                }
                rewarded_items += 1;
            }
        }

        // 8. Reward Currencies (`QuestHandler.cpp:843-844`)
        for cur in &rew.currency {
            if cur.id == 0 || cur.quantity == 0 {
                continue;
            }
            let currency_entry = hub
                .catalogs
                .currency_types_store
                .as_deref()
                .and_then(|store| store.get(cur.id))
                .cloned();
            let updated = hub.core.with_owned_player_mut_like_cpp(|player| {
                modify_choice_currency_like_cpp(
                    player,
                    cur.id,
                    cur.quantity,
                    currency_entry.as_ref(),
                )
            });
            if let Some(Some((currency, max_qty))) = updated {
                hub.core.send_packet(&SetCurrency {
                    type_id: cur.id as i32,
                    quantity: currency.quantity.min(i32::MAX as u32) as i32,
                    flags: u32::from(currency.flags),
                    weekly_quantity: Some(currency.weekly_quantity.min(i32::MAX as u32) as i32),
                    tracked_quantity: Some(currency.tracked_quantity.min(i32::MAX as u32) as i32),
                    max_quantity: (max_qty > 0).then(|| max_qty.min(i32::MAX as u32) as i32),
                    total_earned: Some(currency.earned_quantity.min(i32::MAX as u32) as i32),
                    suppress_chat_log: false,
                    quantity_change: Some(cur.quantity),
                    quantity_gain_source: None,
                    quantity_lost_source: None,
                    first_craft_operation_id: None,
                    next_recharge_time: None,
                    recharge_cycle_start_time: None,
                    overflown_currency_id: None,
                });
                if cur.quantity > 0 {
                    let _ = hub
                        .shared()
                        .update_achievement_criteria_with_asset_like_cpp(
                            wow_world_core::session::CriteriaTypeLikeCpp::CurrencyGained,
                            cur.id,
                            cur.quantity as u64,
                        );
                }
                rewarded_currencies += 1;
            }
        }

        // 9. Reward Factions (`QuestHandler.cpp:846-847`)
        let faction_store = hub.catalogs.factions.store.clone();
        let friendship_store = hub.catalogs.friendship_rep_reaction_store.clone();
        let paragon_store = hub.catalogs.paragon_reputation_store.clone();
        let currency_store = hub.catalogs.currency_types_store.clone();
        let spillover_store = hub.catalogs.reputation_spillover_template_store.clone();
        let rep_gain_rate = hub.config.reputation_rates_like_cpp().gain;
        let (player_race, player_class) = hub
            .core
            .with_owned_player_like_cpp(|p| (p.unit().data().race, p.unit().data().class_id))
            .unwrap_or((1, 1));

        if let Some(faction_store) = faction_store.as_deref() {
            for fac in &rew.faction {
                if fac.id == 0 || fac.quantity == 0 {
                    continue;
                }
                let Some(faction_entry) = faction_store.get(fac.id).cloned() else {
                    continue;
                };
                let db_spillover = spillover_store.as_deref().and_then(|s| s.get(fac.id));
                let options = wow_progression::mgr::SetReputationOptionsLikeCpp {
                    incremental: true,
                    spillover_only: false,
                    no_spillover: false,
                    reputation_gain_rate: rep_gain_rate,
                    paragon_reward_quest_status_none_like_cpp: true,
                    renown_current_level_like_cpp: 0,
                    renown_currency_increased_cap_quantity_like_cpp: 0,
                    player_race,
                    player_class,
                };
                let rep_update = hub.mutate_reputation_mgr_like_cpp(|mgr| {
                    let outcome = mgr.set_reputation_like_cpp(
                        &faction_entry,
                        fac.quantity,
                        options,
                        faction_store,
                        db_spillover,
                        friendship_store.as_deref(),
                        paragon_store.as_deref(),
                        currency_store.as_deref(),
                    );
                    let packet = outcome.send_state_rep_list_id.map(|rep_list_id| {
                        set_faction_standing_packet_like_cpp(mgr, Some(rep_list_id))
                    });
                    let rep_snapshot =
                        wow_world_core::session::collect_reputation_criteria_snapshot_like_cpp(
                            mgr,
                            &outcome,
                            faction_store,
                            player_race,
                            player_class,
                        );
                    (packet, rep_snapshot)
                });
                if let Some((packet, rep_snapshot)) = rep_update {
                    if let Some(pkt) = packet {
                        hub.core.send_packet(&pkt);
                    }
                    hub.shared()
                        .dispatch_reputation_criteria_snapshot_like_cpp(&rep_snapshot);
                }
                rewarded_factions += 1;
            }
        }
    }

    PlayerChoiceResponseOutcomeLikeCpp::Applied {
        choice_id: stage.choice_id,
        response_id: stage.response_id,
        response_identifier: stage.response_identifier,
        script_callbacks_invoked: stage.script_callbacks_invoked,
        rewarded_title: stage.rewarded_title,
        rewarded_package_items: stage.rewarded_package_items,
        rewarded_skill: stage.rewarded_skill,
        rewarded_honor: stage.rewarded_honor,
        rewarded_money: stage.rewarded_money,
        rewarded_xp: if xp_actually_granted {
            stage.xp_to_grant
        } else {
            0
        },
        rewarded_items,
        rewarded_currencies,
        rewarded_factions,
    }
}

/// C++ `Player::RewardQuestPackage(packageId, ItemContext::NONE)` (`Player.cpp:14582-14623`).
fn reward_quest_package_for_choice_like_cpp(
    hub: &mut HubMut<'_>,
    item_guid_generator: &ObjectGuidGenerator,
    player_guid: ObjectGuid,
    package_id: u32,
) -> usize {
    let Some(store) = hub.catalogs.quests.package_item_store.clone() else {
        return 0;
    };
    let player_race = hub
        .core
        .with_owned_player_like_cpp(|p| p.unit().data().race)
        .unwrap_or(1);
    let primary: Vec<(u32, u32)> = store
        .quest_package_items_like_cpp(package_id)
        .filter(|entry| {
            QuestRewardCx::can_select_quest_package_item_like_cpp(
                entry,
                hub.catalogs.item_store().map(std::sync::Arc::as_ref),
                hub.catalogs.item_stats_store().map(std::sync::Arc::as_ref),
                player_race,
            )
        })
        .filter_map(|entry| {
            let id = u32::try_from(entry.item_id).ok()?;
            (id > 0 && entry.item_quantity > 0).then_some((id, entry.item_quantity))
        })
        .collect();

    let selected = if !primary.is_empty() {
        primary
    } else {
        store
            .quest_package_items_fallback_like_cpp(package_id)
            .filter_map(|entry| {
                let id = u32::try_from(entry.item_id).ok()?;
                (id > 0 && entry.item_quantity > 0).then_some((id, entry.item_quantity))
            })
            .collect()
    };

    let mut granted = 0usize;
    for (item_id, qty) in selected {
        if grant_choice_item_in_backpack_like_cpp(
            hub,
            item_guid_generator,
            player_guid,
            item_id,
            qty,
            &[],
        ) {
            granted += 1;
        }
    }
    granted
}

fn grant_choice_item_in_backpack_like_cpp(
    hub: &mut HubMut<'_>,
    item_guid_generator: &ObjectGuidGenerator,
    player_guid: ObjectGuid,
    item_id: u32,
    quantity: u32,
    bonus_list_ids: &[i32],
) -> bool {
    let (max_stack, inventory_type, max_durability) = hub
        .catalogs
        .item_stats_store()
        .and_then(|s| s.sparse_template(item_id))
        .map(|t| {
            (
                t.stackable.max(1) as u32,
                u8::try_from(t.inventory_type).ok(),
                t.max_durability,
            )
        })
        .unwrap_or((1, None, 0));
    let add_count = quantity.max(1);

    let stored = hub
        .core
        .with_owned_player_mut_like_cpp(|player| {
            let slot_count = match player.inventory_slot_count() {
                0 => INVENTORY_DEFAULT_SIZE,
                count => count,
            };
            let backpack_end = INVENTORY_SLOT_ITEM_START
                .saturating_add(slot_count)
                .min(INVENTORY_SLOT_ITEM_END);
            let in_world = player.unit().world().object().is_in_world();

            let existing = (INVENTORY_SLOT_ITEM_START..backpack_end).find_map(|slot| {
                let inv = player.inventory_runtime_like_cpp();
                let guid = player
                    .get_item_by_pos(INVENTORY_SLOT_BAG_0, slot)
                    .or_else(|| inv.inventory_items().get(&slot).map(|r| r.guid))?;
                let obj = inv.item_objects().get(&guid)?;
                if obj.object().entry() != item_id || obj.update_state() == ItemUpdateState::Removed
                {
                    return None;
                }
                let next = obj.count().checked_add(add_count)?;
                (next <= max_stack).then_some((slot, guid, next))
            });

            let free_slot = if existing.is_none() {
                (INVENTORY_SLOT_ITEM_START..backpack_end).find(|&slot| {
                    player.get_item_by_pos(INVENTORY_SLOT_BAG_0, slot).is_none()
                        && !player
                            .inventory_runtime_like_cpp()
                            .inventory_items()
                            .contains_key(&slot)
                })
            } else {
                None
            };

            let (slot_in_bag, item_guid, new_stack_count, created_new) =
                if let Some((_slot, guid, next)) = existing {
                    if let Some(obj) = player
                        .inventory_runtime_mut_like_cpp()
                        .item_objects_mut()
                        .get_mut(&guid)
                    {
                        obj.set_count(next);
                        if obj.update_state() != ItemUpdateState::New {
                            obj.set_state(ItemUpdateState::Changed);
                        }
                    }
                    (-1i32, guid, next, false)
                } else {
                    let free_slot = free_slot?;
                    let db_guid = item_guid_generator.generate();
                    let guid = ObjectGuid::create_item(player_guid.realm_id(), db_guid);
                    let stored_count = add_count.min(max_stack);
                    let mut item = Item::new(0);
                    item.object_mut().create(guid);
                    item.object_mut().set_entry(item_id);
                    item.set_owner_guid(player_guid);
                    item.set_contained_in(player_guid);
                    item.set_slot(free_slot);
                    item.set_count(stored_count);
                    if in_world {
                        item.object_mut().add_to_world();
                    }
                    let inv = player.inventory_runtime_mut_like_cpp();
                    inv.store_item_object_like_cpp(item);
                    inv.store_item_in_slot_like_cpp(
                        free_slot,
                        PlayerInventoryItem {
                            guid,
                            entry_id: item_id,
                            db_guid: u64::try_from(db_guid).unwrap_or(0),
                            inventory_type,
                        },
                    );
                    let _ = player.store_top_level_item(free_slot, guid);
                    (i32::from(free_slot), guid, stored_count, true)
                };

            let inv = player.inventory_runtime_like_cpp();
            let total_in_inventory: i32 = inv
                .inventory_items()
                .values()
                .filter(|r| r.entry_id == item_id)
                .map(|r| {
                    inv.item_objects()
                        .get(&r.guid)
                        .filter(|obj| obj.update_state() != ItemUpdateState::Removed)
                        .map_or(0, Item::count)
                })
                .fold(0u32, u32::saturating_add)
                .min(i32::MAX as u32) as i32;

            Some((
                slot_in_bag,
                item_guid,
                new_stack_count,
                created_new,
                total_in_inventory,
            ))
        })
        .flatten();

    let Some((slot_in_bag, item_guid, new_stack_count, created_new, quantity_in_inventory)) =
        stored
    else {
        return false;
    };

    let map_id = hub.core.player_map_id_like_cpp();
    if created_new {
        hub.core.send_packet(&UpdateObject::create_stored_items(
            vec![ItemCreateData {
                item_guid,
                entry_id: item_id as i32,
                owner_guid: player_guid,
                contained_in: player_guid,
                stack_count: new_stack_count,
                dynamic_flags: 0,
                durability: max_durability,
                max_durability,
                random_properties_seed: 0,
                random_properties_id: 0,
                enchantments: [ItemEnchantmentValuesUpdate::default(); 13],
                gems: Vec::new(),
                context: 0,
                container_slots: 0,
                container_item_guids: [ObjectGuid::EMPTY; 36],
            }],
            map_id,
        ));
        if let Ok(slot_u8) = u8::try_from(slot_in_bag) {
            let mut values = ActivePlayerDataValues::default();
            if let Some(slot_ref) = values.inv_slots.get_mut(usize::from(slot_u8)) {
                *slot_ref = item_guid;
                let mut mask = UpdateMask::new(ACTIVE_PLAYER_DATA_BITS);
                mask.set(ACTIVE_PLAYER_DATA_INV_SLOTS_PARENT_BIT);
                mask.set(ACTIVE_PLAYER_DATA_INV_SLOTS_FIRST_BIT + usize::from(slot_u8));
                hub.core
                    .send_player_values_update_like_cpp(&PlayerValuesUpdate {
                        changed_object_type_mask: 1 << TYPEID_ACTIVE_PLAYER,
                        object_data: None,
                        unit_data: None,
                        player_data: None,
                        active_player_data: Some(ActivePlayerDataUpdate {
                            mask,
                            values,
                            local_flags: 0,
                            transport_server_time: 0,
                            rest_info_change_masks: [0; 2],
                        }),
                        derived_stats: None,
                    });
            }
        }
    } else {
        hub.core.send_packet(&UpdateObject::item_stack_count_update(
            item_guid,
            map_id,
            new_stack_count,
        ));
    }

    hub.core.send_packet_realm(&ItemPushResult {
        player_guid,
        slot: INVENTORY_SLOT_BAG_0,
        slot_in_bag,
        item: ItemInstance {
            item_id: item_id as i32,
            item_bonus: (!bonus_list_ids.is_empty()).then(|| ItemBonuses {
                context: 0,
                bonus_list_ids: bonus_list_ids.to_vec(),
            }),
            ..ItemInstance::default()
        },
        quantity: add_count.min(i32::MAX as u32) as i32,
        quantity_in_inventory,
        item_guid,
        pushed: true,
        created: false,
        display_text: ItemPushResultDisplayType::Normal,
        ..Default::default()
    });
    true
}

fn modify_choice_currency_like_cpp(
    player: &mut Player,
    currency_id: u32,
    delta: i32,
    currency_entry: Option<&wow_data::CurrencyTypesEntry>,
) -> Option<(PlayerCurrency, u32)> {
    if currency_id == 0 || delta == 0 {
        return None;
    }
    let currencies = &mut player.gameplay_state_mut().currencies;
    if delta > 0 {
        let add = delta as u32;
        let entry = currencies.entry(currency_id).or_insert(PlayerCurrency {
            state: PlayerCurrencyState::New,
            quantity: 0,
            weekly_quantity: 0,
            tracked_quantity: 0,
            increased_cap_quantity: 0,
            earned_quantity: 0,
            flags: 0,
        });
        let max_quantity = currency_entry
            .map(|e| currency_max_quantity_cpp(e, entry))
            .unwrap_or(0);
        let next_qty = entry.quantity.saturating_add(add);
        entry.quantity = if max_quantity > 0 {
            next_qty.min(max_quantity)
        } else {
            next_qty
        };
        entry.weekly_quantity = entry.weekly_quantity.saturating_add(add);
        entry.earned_quantity = entry.earned_quantity.saturating_add(add);
        if entry.state != PlayerCurrencyState::New {
            entry.state = PlayerCurrencyState::Changed;
        }
        Some((*entry, max_quantity))
    } else {
        if !plan_remove_currency_like_cpp(currencies, currency_id, delta.unsigned_abs()) {
            return None;
        }
        currencies.get(&currency_id).copied().map(|cur| {
            let max_quantity = currency_entry
                .map(|e| currency_max_quantity_cpp(e, &cur))
                .unwrap_or(0);
            (cur, max_quantity)
        })
    }
}
