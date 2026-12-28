// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Self CREATE construction is separate from delivery. Existing partial payload
//! semantics are preserved; this is not yet a single coherent whole-Player snapshot.
//! (#1363 slice 13a; moved from the World `handlers/travel/worldport_create.rs`.)
use wow_core::{ObjectGuid, guid::HighGuid};
use wow_packet::packets::update::{PlayerCombatStats, UpdateObject};

use super::WorldportHostLikeCpp;

pub fn prepare_player_self_create_for_teleport_like_cpp<H: WorldportHostLikeCpp>(
    host: &H,
) -> Option<UpdateObject> {
    let Some(guid) = host.player_guid() else {
        return None;
    };
    let Some(pos) = host.hub_ref().player_position_like_cpp() else {
        return None;
    };
    let map_id = host.core().player_map_id_like_cpp();
    let Some((zone_id, _area_id)) = host.hub_ref().player_zone_area_like_cpp() else {
        return None;
    };
    let race = host.hub_ref().player_race_like_cpp();
    let class = host.hub_ref().player_class_like_cpp();
    let gender = host.hub_ref().player_gender_like_cpp();
    let level = host.hub_ref().player_level_like_cpp();
    let (Some(player_xp), Some(player_next_level_xp), Some(scaling_level_delta)) = (
        host.hub_ref().resolved_player_xp_like_cpp(),
        host.hub_ref().resolved_player_next_level_xp_like_cpp(),
        host.hub_ref()
            .resolved_player_scaling_level_delta_like_cpp(),
    ) else {
        return None;
    };
    let Some(player_money) = host.resolved_player_money_like_cpp() else {
        return None;
    };

    // Equipped items drive the visible model; inventory slot GUIDs and live physical
    // Item/Bag CREATE blocks are re-sent like C++ `Player::BuildCreateUpdateBlockForPlayer`
    // (`Player.cpp:3586-3608`, #12 / #NEXT.R8.ENTITIES.1229).
    let mut visible_items = [(0i32, 0u16, 0u16); 19];
    let Some(inventory_items) = ({
        let (state, hub) = host.split_inventory_ref();
        state.resolved_inventory_items_like_cpp(hub)
    }) else {
        return None;
    };
    for (slot, item) in inventory_items {
        if (slot as usize) < 19 {
            visible_items[slot as usize] = (item.entry_id as i32, 0, 0);
        }
    }

    let (inv_slots, item_creates, live_visible_items, live_display_id, live_combat_snapshot) = host
        .core()
        .with_owned_player_like_cpp(|player| {
            let mut inv_slots = [ObjectGuid::EMPTY; 141];
            let mut items: Vec<_> = player
                .inventory_runtime_like_cpp()
                .item_objects()
                .values()
                .filter(|item| item.update_state() != wow_constants::ItemUpdateState::Removed)
                .collect();
            items.sort_by_key(|item| (item.bag_slot(), item.slot(), item.object().guid()));

            let mut item_creates = Vec::with_capacity(items.len());
            for item in items {
                let item_guid = item.object().guid();
                let bag_slot = item.bag_slot();
                let slot = item.slot();
                if bag_slot == wow_entities::INVENTORY_SLOT_BAG_0 && usize::from(slot) < 141 {
                    inv_slots[usize::from(slot)] = item_guid;
                }
                let data = item.data();
                let (container_slots, container_item_guids) =
                    if bag_slot == wow_entities::INVENTORY_SLOT_BAG_0 {
                        if let Some(bag) = player.inventory().bag_at(slot) {
                            let mut guids = [ObjectGuid::EMPTY; 36];
                            for (i, slot_guid) in bag.slots.iter().take(36).enumerate() {
                                if let Some(child) = slot_guid {
                                    guids[i] = *child;
                                }
                            }
                            (u32::from(bag.bag_size).min(36), guids)
                        } else {
                            (0, [ObjectGuid::EMPTY; 36])
                        }
                    } else {
                        (0, [ObjectGuid::EMPTY; 36])
                    };

                let enchantments = std::array::from_fn(|i| {
                    let e = data.enchantments[i];
                    wow_packet::packets::update::ItemEnchantmentValuesUpdate {
                        item_enchantment_mask: if e.id != 0 { 0x1F } else { 0 },
                        id: e.id,
                        duration: e.duration,
                        charges: e.charges,
                        field_a: e.field_a,
                        field_b: e.field_b,
                    }
                });
                let gems = data
                    .gems
                    .iter()
                    .map(|g| {
                        let mut bonus_list_ids = [0u16; 16];
                        for (i, &id) in g.bonus_list_ids.iter().take(16).enumerate() {
                            bonus_list_ids[i] = id;
                        }
                        wow_packet::packets::update::SocketedGemValuesUpdate {
                            socketed_gem_mask: if g.item_id != 0 { 0x07 } else { 0 },
                            item_id: g.item_id,
                            context: g.context,
                            bonus_list_ids,
                        }
                    })
                    .collect();

                item_creates.push(wow_packet::packets::update::ItemCreateData {
                    item_guid,
                    entry_id: item.object().entry() as i32,
                    owner_guid: if data.owner.is_empty() {
                        guid
                    } else {
                        data.owner
                    },
                    contained_in: if data.contained_in.is_empty() {
                        guid
                    } else {
                        data.contained_in
                    },
                    stack_count: data.stack_count.max(1),
                    dynamic_flags: data.dynamic_flags,
                    durability: data.durability,
                    max_durability: data.max_durability,
                    random_properties_seed: data.property_seed,
                    random_properties_id: data.random_properties_id,
                    enchantments,
                    gems,
                    context: data.context as u8,
                    container_slots,
                    container_item_guids,
                });
            }
            let live_visible = player
                .data()
                .visible_items
                .map(|v| (v.item_id, v.item_appearance_mod_id, v.item_visual));
            let unit_data = player.unit().data();
            let live_display = u32::try_from(unit_data.display_id)
                .ok()
                .filter(|&id| id > 0);
            let live_stats = (
                *player.effective_combat_stats_like_cpp(),
                unit_data.max_health,
                unit_data.base_mana,
                player.get_max_power(wow_constants::PowerType::Mana),
            );
            (
                inv_slots,
                item_creates,
                Some(live_visible),
                live_display,
                Some(live_stats),
            )
        })
        .unwrap_or_else(|| ([ObjectGuid::EMPTY; 141], Vec::new(), None, None, None));

    if let Some(live_visible) = live_visible_items {
        for (slot, entry) in live_visible.into_iter().enumerate() {
            if entry.0 != 0 {
                visible_items[slot] = entry;
            }
        }
    }

    let Some((health, max_health_vitals, _)) = host.hub_ref().resolved_player_vitals_like_cpp()
    else {
        return None;
    };
    let health = health.max(1);
    let combat =
        if let Some((eff, unit_max_hp, unit_base_mana, unit_max_mana)) = live_combat_snapshot {
            let fallback_max_hp = i64::from(max_health_vitals.max(health))
                .max(unit_max_hp.min(i64::MAX as u64) as i64);
            let max_health = if eff.max_health > 0 {
                eff.max_health.max(i64::from(health))
            } else {
                fallback_max_hp
            };
            let base_mana = if eff.base_mana > 0 {
                eff.base_mana
            } else {
                unit_base_mana
            };
            let max_mana = if eff.max_mana > 0 {
                eff.max_mana
            } else {
                i64::from(unit_max_mana).max(60)
            };
            let mod_damage_done_percent = std::array::from_fn(|i| {
                if eff.mod_damage_done_percent[i] == 0.0 {
                    1.0
                } else {
                    eff.mod_damage_done_percent[i]
                }
            });
            let mod_healing_done_pct = if eff.mod_healing_done_percent == 0.0 {
                1.0
            } else {
                eff.mod_healing_done_percent
            };
            PlayerCombatStats {
                health: i64::from(health),
                max_health,
                stats: eff.stats,
                stat_pos_buff: eff.stat_pos_buff,
                stat_neg_buff: eff.stat_neg_buff,
                base_armor: eff.armor,
                school_resistances: std::array::from_fn(|i| eff.resistances[i + 1]),
                base_mana,
                max_mana,
                attack_power: eff.attack_power,
                attack_power_mod_pos: eff.attack_power_mod_pos,
                attack_power_multiplier: eff.attack_power_multiplier,
                ranged_attack_power: eff.ranged_attack_power,
                ranged_attack_power_mod_pos: eff.ranged_attack_power_mod_pos,
                ranged_attack_power_multiplier: eff.ranged_attack_power_multiplier,
                min_damage: eff.weapon_damage[0][0].max(eff.min_damage),
                max_damage: eff.weapon_damage[0][1].max(eff.max_damage),
                min_ranged_damage: eff.weapon_damage[2][0].max(eff.min_ranged_damage),
                max_ranged_damage: eff.weapon_damage[2][1].max(eff.max_ranged_damage),
                block_pct: eff.block_pct,
                dodge_pct: eff.dodge_pct,
                dodge_from_attr: eff.dodge_from_attr,
                parry_pct: eff.parry_pct,
                parry_from_attr: eff.parry_from_attr,
                crit_pct: eff.crit_pct,
                ranged_crit_pct: eff.ranged_crit_pct,
                offhand_crit_pct: eff.offhand_crit_pct,
                spell_crit_pct: eff.spell_crit_pct,
                combat_ratings: eff.combat_ratings,
                mod_damage_done_pos: eff.mod_damage_done_pos,
                mod_damage_done_neg: eff.mod_damage_done_neg,
                mod_healing_done_pos: eff.mod_healing_done_pos,
                mod_damage_done_percent,
                mod_healing_done_pct,
                mod_target_resistance: eff.mod_target_resistance,
                mod_target_physical_resistance: eff.mod_target_physical_resistance,
                versatility_bonus: eff.versatility_bonus,
                override_spell_power_by_ap_percent: eff.override_spell_power_by_ap_percent,
                override_ap_by_spell_power_percent: eff.override_ap_by_spell_power_percent,
            }
        } else {
            PlayerCombatStats {
                health: i64::from(health),
                max_health: i64::from(max_health_vitals.max(health)),
                ..PlayerCombatStats::default()
            }
        };

    let quest_log = host.quest_log_create_entries_like_cpp();
    let account_toys = {
        let (state, hub) = host.split_lifecycle_ref();
        state.account_toy_active_player_rows_like_cpp(hub)
    };
    let account_heirlooms = {
        let (state, hub) = host.split_lifecycle_ref();
        state.account_heirloom_active_player_rows_like_cpp(hub)
    };
    let account_transmog = host
        .hub_ref()
        .account_transmog_active_player_rows_like_cpp();
    let Some(trait_configs) = host.hub_ref().owned_trait_configs_for_create_like_cpp() else {
        return None;
    };
    // PlayerData::WriteCreate serializes current Player fields, not a new
    // login query (UpdateFields.cpp:1777,1822-1825). Missing owner is not empty.
    let Some(customizations) = host.hub_ref().owned_player_customizations_like_cpp() else {
        return None;
    };
    let Some((self_res_spells, no_reagent_cost_mask, explored_zones, summon)) =
        host.core().with_owned_player_like_cpp(|player| {
            (
                player.self_res_spells().to_vec(),
                player.no_reagent_cost_mask_like_cpp(),
                *player.explored_zones_blocks_like_cpp(),
                player
                    .unit()
                    .minion_guid_like_cpp()
                    .unwrap_or(ObjectGuid::EMPTY),
            )
        })
    else {
        return None;
    };
    let player_customizations = customizations
        .into_iter()
        .map(
            |choice| wow_packet::packets::update::ChrCustomizationChoiceValuesUpdate {
                option_id: choice.option_id,
                choice_id: choice.choice_id,
            },
        )
        .collect();
    let party_type = host.core().party_member_party_type_like_cpp();
    let display_id = live_display_id
        .unwrap_or_else(|| crate::character_creation::default_display_id(race, gender));

    // Rebuild the active SkillInfo rows from the canonical login skill
    // records. This preserves persisted/default values across far
    // teleports instead of re-running LearnDefaultSkills with fabricated
    // level×5 ranks.
    let skill_info: Vec<(u16, u16, u16, u16, u16, i16, u16)> =
        if let (Some(skill_store), Some(skill_line_store), Some(skill_tiers_store)) = (
            host.hub_ref().catalogs.skill_store(),
            host.hub_ref().catalogs.skill_line_store(),
            host.hub_ref().catalogs.skill_tiers_store(),
        ) {
            let Some(player_skill_records) =
                host.hub_ref().resolved_player_skill_records_like_cpp()
            else {
                return None;
            };
            let mut skill_records: Vec<_> = player_skill_records.values().collect();
            skill_records.sort_by_key(|skill| skill.skill_id);
            skill_records
                .into_iter()
                .filter_map(|skill| {
                    skill_store.loaded_skill_info_like_cpp(
                        skill.skill_id,
                        race,
                        class,
                        level,
                        skill.value,
                        skill.max,
                        skill_line_store,
                        skill_tiers_store,
                    )
                })
                .map(|entry| {
                    (
                        entry.skill_id,
                        entry.step,
                        entry.rank,
                        entry.starting_rank,
                        entry.max_rank,
                        entry.temp_bonus,
                        entry.perm_bonus,
                    )
                })
                .collect()
        } else {
            Vec::new()
        };

    let mut player_pkt = UpdateObject::create_player_with_party_type(
        guid,
        race,
        class,
        gender,
        level,
        display_id,
        &pos,
        map_id,
        zone_id,
        true, // is_self -> ActivePlayer fields
        visible_items,
        inv_slots,
        combat,
        skill_info,
        player_money,
        quest_log,
        party_type,
    );
    let Some((player_flags, player_flags_ex)) = host.resolved_player_flags_for_create_like_cpp()
    else {
        return None;
    };
    let (aura_state, unit_flags2, guild_guid) =
        host.core().canonical_player_snapshot_like_cpp(|player| {
            (
                player
                    .unit()
                    .subsystems()
                    .auras
                    .build_aura_state_update_for_target(guid),
                player.unit().data().flags2,
                player.unit().guild_guid_like_cpp(),
            )
        })?;
    player_pkt.set_player_aura_state_like_cpp(aura_state);
    player_pkt.set_player_unit_flags2_like_cpp(unit_flags2);
    player_pkt.set_player_guild_guid_like_cpp(guild_guid);
    player_pkt.set_player_flags_like_cpp(player_flags, player_flags_ex);
    player_pkt.set_player_xp_like_cpp(player_xp.min(i32::MAX as u32) as i32);
    player_pkt.set_player_next_level_xp_like_cpp(player_next_level_xp.min(i32::MAX as u32) as i32);
    player_pkt
        .set_player_max_level_like_cpp(host.hub_ref().player_active_max_level_like_cpp() as i32);
    player_pkt.set_player_scaling_level_delta_like_cpp(scaling_level_delta);
    let (Some(rest_threshold), Some(rest_state)) = (
        host.hub_ref().resolved_xp_rest_threshold_like_cpp(),
        host.hub_ref().resolved_xp_rest_state_like_cpp(),
    ) else {
        return None;
    };
    player_pkt.set_player_rest_info_like_cpp(0, rest_threshold, rest_state);
    player_pkt.set_player_account_guids_like_cpp(
        ObjectGuid::create_global(HighGuid::WowAccount, 0, host.core().account_id as i64),
        ObjectGuid::create_global(
            HighGuid::BNetAccount,
            0,
            host.core().battlenet_account_id() as i64,
        ),
    );
    player_pkt.set_player_collection_dynamic_fields_like_cpp(
        account_toys,
        account_heirlooms,
        account_transmog,
        trait_configs,
    );
    player_pkt.set_player_self_res_spells(self_res_spells);
    if let Some((pet_stable, num_stable_slots)) = host
        .hub_ref()
        .active_player_pet_stable_create_data_like_cpp()
    {
        player_pkt.set_player_pet_stable_like_cpp(Some(pet_stable), num_stable_slots);
    }
    player_pkt.set_player_no_reagent_cost_mask_like_cpp(no_reagent_cost_mask);
    player_pkt.set_player_explored_zones(explored_zones);
    player_pkt.set_player_summon_guid_like_cpp(summon);
    let Some(action_buttons) = host
        .hub_ref()
        .represented_action_buttons_snapshot_like_cpp()
    else {
        return None;
    };
    player_pkt.set_player_action_buttons_like_cpp(action_buttons);
    player_pkt.set_player_customizations_like_cpp(player_customizations);
    let own_transport = if let Some(transport_info) = host
        .core()
        .canonical_player_snapshot_like_cpp(|player| {
            player.gameplay_state().transport.as_ref().map(|st| {
                wow_packet::packets::movement::TransportInfo {
                    guid: st.guid,
                    x: st.x,
                    y: st.y,
                    z: st.z,
                    o: st.orientation,
                    seat: st.seat,
                    time: st.time,
                    prev_time: st.prev_time,
                    vehicle_id: st.vehicle_id,
                }
            })
        })
        .flatten()
    {
        player_pkt.set_player_movement_transport_like_cpp(transport_info);
        crate::login_session::transport_restore::live_own_transport_create_block_for_worldport_like_cpp(
            host,
            map_id,
            wow_world_core::session::game_time_ms_like_cpp(),
        )
    } else {
        None
    };
    if !item_creates.is_empty() || own_transport.is_some() {
        let _ = wow_world_lifecycle::login_transport::compose_init_self_create_blocks_like_cpp(
            &mut player_pkt,
            item_creates,
            own_transport,
            Vec::new(),
        );
    }
    Some(player_pkt)
}
