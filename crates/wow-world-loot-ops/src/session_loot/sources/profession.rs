// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.208 live profession salvage & gathering loot delivery
//! (`SpellEffects.cpp:2200-2235`, `3448-3462`, `3794-3865`, `4518-4570`):
//! - `SPELL_EFFECT_DISENCHANT` (`99`)
//! - `SPELL_EFFECT_PROSPECTING` (`127`)
//! - `SPELL_EFFECT_MILLING` (`158`)
//! - `SPELL_EFFECT_SKINNING` (`95`)
//! - `SPELL_EFFECT_PICKPOCKET` (`71`)

use wow_core::ObjectGuid;
use wow_data::CreatureDifficultyStoreLikeCpp;
use wow_loot::{CreatureLoot, LootEntry, LootStoreKind, loot_is_looted_like_cpp};
use wow_packet::packets::item::ItemInstance;
use wow_packet::packets::loot::{
    LOOT_ERROR_ALREADY_PICKPOCKETED_LIKE_CPP, LOOT_RESPONSE_DEFAULT_THRESHOLD_LIKE_CPP,
    LOOT_TYPE_DISENCHANTING_LIKE_CPP, LOOT_TYPE_MILLING_LIKE_CPP, LOOT_TYPE_PICKPOCKETING_LIKE_CPP,
    LOOT_TYPE_PROSPECTING_LIKE_CPP, LOOT_TYPE_SKINNING_LIKE_CPP, LootItemData, LootResponse,
};
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::{
    ItemValuationCatalogsLikeCpp, SKILL_INSCRIPTION_LIKE_CPP, SKILL_JEWELCRAFTING_LIKE_CPP,
    SKILL_SKINNING_LIKE_CPP, SkillUpConfigLikeCpp, skinning_required_skill_343_like_cpp,
};
use wow_world_loot::loot_type_for_client_like_cpp;
use wow_world_spell::PendingProfessionLootSignalLikeCpp;

use super::{
    LOOT_MODE_DEFAULT_LIKE_CPP, LootSessionHostLikeCpp,
    generate_represented_disenchant_loot_template_entries_like_cpp,
    generate_represented_gameobject_loot_items_for_store_like_cpp,
    next_represented_loot_object_guid_like_cpp,
};

/// C++ `Creature::StartPickPocketRefillTimer` (`Creature.h`): 10 minutes (`600` seconds).
pub const PICKPOCKET_REFILL_TIME_SECS_LIKE_CPP: i64 = 600;

/// Exact C++ `Spell::EffectPickPocket` (`SpellEffects.cpp:2222-2224`) extra copper formula:
/// `uint32(10 * (urand(0, creature_lvl / 2) + urand(0, player_lvl / 2)) * rate_drop_money)`.
#[must_use]
pub fn pickpocket_extra_money_like_cpp(
    creature_level: i32,
    player_level: u8,
    roll_creature: u32,
    roll_player: u32,
    rate_drop_money: f32,
) -> u32 {
    let max_a = u32::try_from(creature_level).unwrap_or(0) / 2;
    let max_b = u32::from(player_level) / 2;
    let a = roll_creature.min(max_a);
    let b = roll_player.min(max_b);
    let raw = (10u32.saturating_mul(a.saturating_add(b)) as f32) * rate_drop_money.max(0.0);
    raw.clamp(0.0, u32::MAX as f32) as u32
}

fn wire_items_for_player_like_cpp(
    items: &[LootEntry],
    player_guid: ObjectGuid,
) -> Vec<LootItemData> {
    items
        .iter()
        .filter(|entry| entry.visible_in_represented_free_for_all_view_like_cpp(player_guid))
        .map(|entry| LootItemData {
            item_type: 0,
            ui_type: entry.free_for_all_ui_type_like_cpp(),
            can_trade_to_tap_list: false,
            loot: ItemInstance {
                item_id: entry.item_id as i32,
                random_properties_seed: entry.random_properties_seed,
                random_properties_id: entry.random_properties_id,
                ..ItemInstance::default()
            },
            loot_list_id: entry.loot_list_id,
            quantity: entry.quantity,
            loot_item_type: 0,
        })
        .collect()
}

fn install_and_send_personal_loot_like_cpp<H: LootSessionHostLikeCpp>(
    host: &mut H,
    owner_guid: ObjectGuid,
    player_guid: ObjectGuid,
    loot_type: u8,
    coins: u32,
    mut items: Vec<LootEntry>,
) {
    for (idx, entry) in items.iter_mut().enumerate() {
        entry.loot_list_id = idx.min(usize::from(u8::MAX)) as u8;
        entry.add_allowed_looter_like_cpp(player_guid);
    }

    let loot_guid =
        next_represented_loot_object_guid_like_cpp(host, owner_guid).unwrap_or(owner_guid);
    let unlooted_count = items
        .iter()
        .filter(|entry| !entry.taken)
        .count()
        .min(usize::from(u8::MAX)) as u8;
    let wire_items = wire_items_for_player_like_cpp(&items, player_guid);

    host.loot_mut().insert_cached_loot_for_owner_like_cpp(
        owner_guid,
        CreatureLoot {
            loot_guid,
            coins,
            unlooted_count,
            loot_type,
            dungeon_encounter_id: 0,
            loot_method: 0,
            loot_master: ObjectGuid::EMPTY,
            round_robin_player: ObjectGuid::EMPTY,
            player_ffa_items: Vec::new(),
            players_looting: vec![player_guid],
            allowed_looters: vec![player_guid],
            items,
            looted_by_player: false,
        },
    );
    host.loot_mut().set_active_loot_guid(owner_guid);
    host.loot_mut()
        .ensure_represented_player_looting_like_cpp(owner_guid, player_guid);

    host.send_packet(&LootResponse {
        owner: owner_guid,
        loot_obj: loot_guid,
        failure_reason: 0,
        acquire_reason: loot_type_for_client_like_cpp(loot_type),
        loot_method: 0,
        threshold: LOOT_RESPONSE_DEFAULT_THRESHOLD_LIKE_CPP,
        coins,
        items: wire_items,
        currencies: Vec::new(),
        acquired: true,
        ae_looting: false,
    });
}

fn mark_item_loot_generated_like_cpp<H: LootSessionHostLikeCpp>(host: &H, item_guid: ObjectGuid) {
    let _ = host.core().mutate_canonical_player_like_cpp(|player| {
        if let Some(item) = player
            .inventory_runtime_mut_like_cpp()
            .item_objects_mut()
            .get_mut(&item_guid)
        {
            item.set_loot_generated(true);
        }
    });
}

/// Deliver a deferred profession/gathering loot signal (`Disenchant`, `Prospecting`,
/// `Milling`, `Skinning`, or `Pickpocket`) strictly outside `MapManager` locks.
pub async fn deliver_profession_loot_signal_like_cpp<H: LootSessionHostLikeCpp>(
    host: &mut H,
    item_valuation: Option<&ItemValuationCatalogsLikeCpp>,
    creature_difficulty: Option<&CreatureDifficultyStoreLikeCpp>,
    player_guid: ObjectGuid,
    signal: PendingProfessionLootSignalLikeCpp,
) {
    if player_guid.is_empty() {
        return;
    }

    match signal {
        PendingProfessionLootSignalLikeCpp::Disenchant {
            item_guid,
            item_entry,
            spell_id,
        } => {
            if !item_guid.is_item() {
                return;
            }
            // C++ `Spell::EffectDisEnchant` (`SpellEffects.cpp:3455`): craft skill-up before fill.
            let _ = host.hub_ref().update_craft_skill_like_cpp(spell_id);

            #[cfg(any(test, feature = "test-fixtures"))]
            let fallback_valuation;
            #[cfg(any(test, feature = "test-fixtures"))]
            let valuation = match item_valuation {
                Some(v) => Some(v),
                None => {
                    fallback_valuation = host
                        .hub_ref()
                        .catalogs
                        .item_valuation_catalogs_for_test_like_cpp();
                    Some(&fallback_valuation)
                }
            };
            #[cfg(not(any(test, feature = "test-fixtures")))]
            let valuation = item_valuation;

            let disenchant_id = valuation.and_then(|val| {
                let template = host
                    .item_stats_store()
                    .and_then(|store| store.random_property_template(item_entry))?;
                host.hub_ref()
                    .catalogs
                    .item_disenchant_loot_with_catalogs_like_cpp(
                        val,
                        item_entry,
                        template.quality as u32,
                        u32::from(template.item_level),
                        true,
                    )
                    .map(|(id, _)| id)
            });

            let items = if let Some(de_id) = disenchant_id {
                let from_store = generate_represented_gameobject_loot_items_for_store_like_cpp(
                    host,
                    de_id,
                    LootStoreKind::Disenchant,
                    LOOT_MODE_DEFAULT_LIKE_CPP,
                    None,
                )
                .await
                .unwrap_or_default();
                if from_store.is_empty() {
                    generate_represented_disenchant_loot_template_entries_like_cpp(
                        host,
                        de_id,
                        player_guid,
                    )
                    .await
                } else {
                    from_store
                }
            } else {
                Vec::new()
            };

            mark_item_loot_generated_like_cpp(host, item_guid);
            install_and_send_personal_loot_like_cpp(
                host,
                item_guid,
                player_guid,
                LOOT_TYPE_DISENCHANTING_LIKE_CPP,
                0,
                items,
            );
        }
        PendingProfessionLootSignalLikeCpp::Prospecting {
            item_guid,
            item_entry,
        } => {
            if !item_guid.is_item() {
                return;
            }
            if SkillUpConfigLikeCpp::default().prospecting_skillup {
                let req_rank = host
                    .item_stats_store()
                    .and_then(|store| store.socket_template(item_entry))
                    .map(|tpl| u32::from(tpl.required_skill_rank))
                    .unwrap_or(0);
                let pure_skill = host
                    .hub_ref()
                    .resolved_player_skill_value_like_cpp(SKILL_JEWELCRAFTING_LIKE_CPP)
                    .unwrap_or(0);
                if pure_skill > 0 {
                    let _ = host.hub_ref().update_gather_skill_like_cpp(
                        SKILL_JEWELCRAFTING_LIKE_CPP,
                        u32::from(pure_skill),
                        req_rank,
                        1,
                        None,
                    );
                }
            }

            let items = generate_represented_gameobject_loot_items_for_store_like_cpp(
                host,
                item_entry,
                LootStoreKind::Prospecting,
                LOOT_MODE_DEFAULT_LIKE_CPP,
                None,
            )
            .await
            .unwrap_or_default();

            mark_item_loot_generated_like_cpp(host, item_guid);
            install_and_send_personal_loot_like_cpp(
                host,
                item_guid,
                player_guid,
                LOOT_TYPE_PROSPECTING_LIKE_CPP,
                0,
                items,
            );
        }
        PendingProfessionLootSignalLikeCpp::Milling {
            item_guid,
            item_entry,
        } => {
            if !item_guid.is_item() {
                return;
            }
            if SkillUpConfigLikeCpp::default().milling_skillup {
                let req_rank = host
                    .item_stats_store()
                    .and_then(|store| store.socket_template(item_entry))
                    .map(|tpl| u32::from(tpl.required_skill_rank))
                    .unwrap_or(0);
                let pure_skill = host
                    .hub_ref()
                    .resolved_player_skill_value_like_cpp(SKILL_INSCRIPTION_LIKE_CPP)
                    .unwrap_or(0);
                if pure_skill > 0 {
                    let _ = host.hub_ref().update_gather_skill_like_cpp(
                        SKILL_INSCRIPTION_LIKE_CPP,
                        u32::from(pure_skill),
                        req_rank,
                        1,
                        None,
                    );
                }
            }

            let items = generate_represented_gameobject_loot_items_for_store_like_cpp(
                host,
                item_entry,
                LootStoreKind::Milling,
                LOOT_MODE_DEFAULT_LIKE_CPP,
                None,
            )
            .await
            .unwrap_or_default();

            mark_item_loot_generated_like_cpp(host, item_guid);
            install_and_send_personal_loot_like_cpp(
                host,
                item_guid,
                player_guid,
                LOOT_TYPE_MILLING_LIKE_CPP,
                0,
                items,
            );
        }
        PendingProfessionLootSignalLikeCpp::Skinning {
            creature_guid,
            creature_entry,
            creature_level,
            is_elite,
            spell_id: _,
        } => {
            if !creature_guid.is_creature() {
                return;
            }
            let map_difficulty_id = host.core().current_map_difficulty_id_like_cpp() as u8;
            let resolved_diff =
                resolved_creature_difficulty_store_like_cpp(host, creature_difficulty);
            let skin_loot_id = host
                .core()
                .with_represented_creature_like_cpp(creature_guid, |c| {
                    c.ai_ownership().skin_loot_id
                })
                .filter(|&id| id != 0)
                .or_else(|| {
                    resolved_diff
                        .map(|store| {
                            store
                                .get_like_cpp(creature_entry, map_difficulty_id)
                                .skin_loot_id
                        })
                        .filter(|&id| id != 0)
                })
                .unwrap_or(0);

            let items = if skin_loot_id != 0 {
                generate_represented_gameobject_loot_items_for_store_like_cpp(
                    host,
                    skin_loot_id,
                    LootStoreKind::Skinning,
                    LOOT_MODE_DEFAULT_LIKE_CPP,
                    None,
                )
                .await
                .unwrap_or_default()
            } else {
                Vec::new()
            };

            install_and_send_personal_loot_like_cpp(
                host,
                creature_guid,
                player_guid,
                LOOT_TYPE_SKINNING_LIKE_CPP,
                0,
                items,
            );

            // C++ `Spell::EffectSkinning` (`SpellEffects.cpp:3823-3864`).
            let req_value = skinning_required_skill_343_like_cpp(creature_level);
            let skinning_skill = host
                .hub_ref()
                .catalogs
                .skill_line_store()
                .map(|store| {
                    store.profession_skill_for_exp_like_cpp(u32::from(SKILL_SKINNING_LIKE_CPP), 0)
                })
                .and_then(|id| u16::try_from(id).ok())
                .filter(|&id| id != 0)
                .unwrap_or(SKILL_SKINNING_LIKE_CPP);
            let pure_skill = host
                .hub_ref()
                .resolved_player_skill_value_like_cpp(skinning_skill)
                .unwrap_or(0);
            if pure_skill > 0 {
                let _ = host.hub_ref().update_gather_skill_like_cpp(
                    skinning_skill,
                    u32::from(pure_skill),
                    req_value,
                    if is_elite { 2 } else { 1 },
                    None,
                );
            }
        }
        PendingProfessionLootSignalLikeCpp::Pickpocket {
            creature_guid,
            creature_entry,
            creature_level,
        } => {
            if !creature_guid.is_creature() {
                return;
            }
            let now = unix_now();
            let can_generate = host
                .core_mut()
                .mutate_world_creature(creature_guid, |creature| {
                    if !creature.is_alive() {
                        return None;
                    }
                    let restore = creature.pickpocket_loot_restore();
                    if restore <= now {
                        creature.set_pickpocket_loot_restore(
                            now.saturating_add(PICKPOCKET_REFILL_TIME_SECS_LIKE_CPP),
                        );
                        Some(true)
                    } else {
                        Some(false)
                    }
                })
                .flatten();

            let Some(can_generate) = can_generate else {
                return;
            };

            if !can_generate {
                // C++ `Spell::EffectPickPocket` (`SpellEffects.cpp:2226-2232`):
                // refill timer active -> send LOOT_ERROR_ALREADY_PICKPOCKETED if looted.
                let already_looted = host
                    .loot()
                    .cached_loot_for_owner_like_cpp(creature_guid)
                    .map(|loot| {
                        (
                            loot.loot_guid,
                            loot.loot_type == LOOT_TYPE_PICKPOCKETING_LIKE_CPP
                                && loot_is_looted_like_cpp(loot),
                        )
                    });
                if let Some((loot_guid, true)) = already_looted {
                    host.send_packet(&LootResponse {
                        owner: creature_guid,
                        loot_obj: loot_guid,
                        failure_reason: LOOT_ERROR_ALREADY_PICKPOCKETED_LIKE_CPP,
                        acquire_reason: 0,
                        loot_method: 0,
                        threshold: LOOT_RESPONSE_DEFAULT_THRESHOLD_LIKE_CPP,
                        coins: 0,
                        items: Vec::new(),
                        currencies: Vec::new(),
                        acquired: false,
                        ae_looting: false,
                    });
                } else if already_looted.is_none() {
                    let loot_guid = next_represented_loot_object_guid_like_cpp(host, creature_guid)
                        .unwrap_or(creature_guid);
                    host.send_packet(&LootResponse {
                        owner: creature_guid,
                        loot_obj: loot_guid,
                        failure_reason: LOOT_ERROR_ALREADY_PICKPOCKETED_LIKE_CPP,
                        acquire_reason: 0,
                        loot_method: 0,
                        threshold: LOOT_RESPONSE_DEFAULT_THRESHOLD_LIKE_CPP,
                        coins: 0,
                        items: Vec::new(),
                        currencies: Vec::new(),
                        acquired: false,
                        ae_looting: false,
                    });
                }
                return;
            }

            let map_difficulty_id = host.core().current_map_difficulty_id_like_cpp() as u8;
            let pickpocket_loot_id =
                resolved_creature_difficulty_store_like_cpp(host, creature_difficulty)
                    .map(|store| {
                        store
                            .get_like_cpp(creature_entry, map_difficulty_id)
                            .pickpocket_loot_id
                    })
                    .unwrap_or(0);

            let items = if pickpocket_loot_id != 0 {
                generate_represented_gameobject_loot_items_for_store_like_cpp(
                    host,
                    pickpocket_loot_id,
                    LootStoreKind::Pickpocketing,
                    LOOT_MODE_DEFAULT_LIKE_CPP,
                    None,
                )
                .await
                .unwrap_or_default()
            } else {
                Vec::new()
            };

            let player_level = host.hub_ref().player_level_like_cpp();
            let max_a = u32::try_from(creature_level).unwrap_or(0) / 2;
            let max_b = u32::from(player_level) / 2;
            let roll_a = wow_core::urand_like_cpp(0, max_a);
            let roll_b = wow_core::urand_like_cpp(0, max_b);
            let coins = pickpocket_extra_money_like_cpp(
                creature_level,
                player_level,
                roll_a,
                roll_b,
                host.loot_drop_rates_like_cpp().money,
            );

            install_and_send_personal_loot_like_cpp(
                host,
                creature_guid,
                player_guid,
                LOOT_TYPE_PICKPOCKETING_LIKE_CPP,
                coins,
                items,
            );
        }
    }
}

fn resolved_creature_difficulty_store_like_cpp<'a, H: LootSessionHostLikeCpp>(
    host: &'a H,
    explicit: Option<&'a CreatureDifficultyStoreLikeCpp>,
) -> Option<&'a CreatureDifficultyStoreLikeCpp> {
    if explicit.is_some() {
        return explicit;
    }
    #[cfg(any(test, feature = "test-fixtures"))]
    {
        host.hub_ref()
            .catalogs
            .creature_difficulty_store_like_cpp
            .as_deref()
    }
    #[cfg(not(any(test, feature = "test-fixtures")))]
    {
        let _ = host;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pickpocket_extra_money_formula_matches_cpp() {
        assert_eq!(pickpocket_extra_money_like_cpp(80, 80, 40, 40, 1.0), 800);
        assert_eq!(pickpocket_extra_money_like_cpp(80, 80, 999, 999, 1.0), 800);
        assert_eq!(pickpocket_extra_money_like_cpp(20, 20, 5, 5, 2.0), 200);
        assert_eq!(pickpocket_extra_money_like_cpp(1, 1, 0, 0, 1.0), 0);
    }
}
