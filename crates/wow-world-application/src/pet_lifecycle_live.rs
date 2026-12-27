// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.210 live Hunter & Warlock pet progression, async
//! `character_pet` / `pet_spell` load & save, `FeedPet` diet check + aura `1539`,
//! `SMSG_PET_SPELLS_MESSAGE` initialization, and `KillRewarder` pet XP
//! (`Player.cpp:28317-28402`, `Pet.cpp:717-767, 1097-1113`, `KillRewarder.cpp:166-169`).
//!
//! All `MapManager` locks are leaf-scoped and dropped strictly before any `.await`
//! or packet delivery.

use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Instant;

use wow_constants::unit::PowerType;
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_entities::{AuraApplicationLikeCpp, MapObjectRecord, Pet, PetType, ReactState};
use wow_packet::packets::update::UpdateObject;
use wow_persistence::{
    CharacterPetPersistRowLikeCpp, ItemTemplateAddonCatalogRequestLikeCpp,
    PetSpellPersistRowLikeCpp,
};
use wow_world_core::session::CharacterPetStableRowLikeCpp;
use wow_world_core::session::connection_identity::unix_now;
use wow_world_loot_ops::LootSessionHostLikeCpp;
use wow_world_spell::{
    OwnerGuardianStatSnapshotLikeCpp, PendingPetLifecycleSignalLikeCpp,
    build_pet_spells_message_for_pet_like_cpp, feed_pet_benefit_pct_like_cpp,
    init_pet_stats_and_spells_for_level_like_cpp, take_pending_pet_lifecycle_signals_like_cpp,
};

use crate::creature_damage::CreatureDamageHostLikeCpp;

static CALL_PET_LOW_GUID: AtomicI64 = AtomicI64::new(0x5500_0000);

fn next_call_pet_low_guid() -> i64 {
    CALL_PET_LOW_GUID.fetch_add(1, Ordering::Relaxed)
}

fn react_state_from_u8(raw: u8) -> ReactState {
    match raw {
        0 => ReactState::Passive,
        2 => ReactState::Aggressive,
        _ => ReactState::Defensive,
    }
}

fn pet_type_from_u8(raw: u8) -> PetType {
    match raw {
        0 => PetType::Summon,
        1 => PetType::Hunter,
        _ => PetType::Hunter,
    }
}

fn resolve_pet_family_u16<H: CreatureDamageHostLikeCpp>(host: &H, entry: u32) -> u16 {
    host.hub_ref()
        .catalogs
        .creature_template_lifecycle_store_like_cpp()
        .and_then(|s| s.get(entry))
        .map_or(0, |tpl| tpl.family.min(u32::from(u16::MAX)) as u16)
}

/// Drain Wave P2.210 post-cast pet lifecycle signals (`CallHunterPet`,
/// `PersistAndInitializePet`, `FeedPet`) strictly outside `MapManager` locks.
pub(crate) async fn drain_pending_pet_lifecycle_signals_like_cpp<H: CreatureDamageHostLikeCpp>(
    host: &mut H,
    player_guid: ObjectGuid,
) {
    let signals = take_pending_pet_lifecycle_signals_like_cpp(player_guid);
    for signal in signals {
        match signal {
            PendingPetLifecycleSignalLikeCpp::CallHunterPet { slot, spawn_pos } => {
                handle_call_hunter_pet_like_cpp(host, player_guid, slot, spawn_pos).await;
            }
            PendingPetLifecycleSignalLikeCpp::PersistAndInitializePet {
                pet_guid,
                pet_number,
                entry,
                pet_type,
                created_by_spell,
                slot,
                level,
            } => {
                handle_persist_and_init_pet_like_cpp(
                    host,
                    player_guid,
                    pet_guid,
                    pet_number,
                    entry,
                    pet_type,
                    created_by_spell,
                    slot,
                    level,
                )
                .await;
            }
            PendingPetLifecycleSignalLikeCpp::FeedPet {
                pet_guid,
                food_item_guid,
                food_entry,
                pet_level,
                food_item_level,
                trigger_spell_id,
            } => {
                handle_feed_pet_like_cpp(
                    host,
                    player_guid,
                    pet_guid,
                    food_item_guid,
                    food_entry,
                    pet_level,
                    food_item_level,
                    trigger_spell_id,
                )
                .await;
            }
        }
    }
}

async fn handle_call_hunter_pet_like_cpp<H: CreatureDamageHostLikeCpp>(
    host: &mut H,
    player_guid: ObjectGuid,
    requested_slot: Option<u8>,
    spawn_pos: Position,
) {
    let owner_guid_low = player_guid.counter() as u64;
    let db_port = host.core().directory.pet_stable_persistence.clone();

    // 1. Load active pet row from DB (`character_pet`) if port installed, else from canonical PetStable.
    let loaded_row: Option<CharacterPetPersistRowLikeCpp> = if let Some(ref port) = db_port {
        if let Ok(rows) = port.load_owner_pets_like_cpp(owner_guid_low).await {
            let pick = requested_slot
                .and_then(|slot| rows.iter().find(|r| r.slot == slot).cloned())
                .or_else(|| rows.iter().find(|r| r.slot < 5).cloned());
            if !rows.is_empty() {
                let summoned_num = pick.as_ref().map_or(0, |r| r.pet_number);
                let stable_rows = rows
                    .into_iter()
                    .map(wow_world_entities::persist_row_to_stable_row_like_cpp);
                host.hub_mut()
                    .load_represented_pet_stable_rows_like_cpp(summoned_num, stable_rows);
            }
            pick
        } else {
            None
        }
    } else {
        None
    };

    let chosen = loaded_row.or_else(|| {
        let state = host
            .hub_ref()
            .player_pet_lifecycle_state_snapshot_like_cpp()?;
        let info = requested_slot
            .and_then(|slot| state.stable.active_pets.get(usize::from(slot))?.as_ref())
            .or_else(|| {
                state
                    .stable
                    .current_pet_index
                    .and_then(|idx| state.stable.active_pets.get(idx as usize)?.as_ref())
            })
            .or_else(|| state.stable.active_pets.iter().find_map(Option::as_ref))?;
        Some(CharacterPetPersistRowLikeCpp {
            pet_number: info.pet_number,
            entry: info.creature_id,
            owner_guid_low,
            model_id: info.display_id,
            level: u16::from(info.level.max(1)),
            exp: info.experience,
            react_state: info.react_state as u8,
            slot: requested_slot.unwrap_or(0),
            name: info.name.clone(),
            renamed: u8::from(info.was_renamed),
            cur_health: info.health,
            cur_mana: info.mana,
            abdata: info.action_bar.clone(),
            save_time: info.last_save_time,
            created_by_spell: info.created_by_spell_id,
            pet_type: info.pet_type as u8,
            specialization: info.specialization_id,
        })
    });
    let Some(row) = chosen else {
        return;
    };

    let loaded_spells = if let Some(ref port) = db_port {
        port.load_pet_spells_like_cpp(row.pet_number)
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let pet_level = row.level.clamp(1, u16::from(u8::MAX)) as u8;
    let owner_snapshot = host
        .core()
        .canonical_player_snapshot_like_cpp(OwnerGuardianStatSnapshotLikeCpp::from_player)
        .unwrap_or_default();
    let xp_for_pet_level = host
        .hub_ref()
        .resolved_player_xp_for_level_like_cpp(pet_level)
        .unwrap_or_else(|| u32::from(pet_level).saturating_mul(400));
    let (template, base_stats, family_spells, default_spells, levelup_spells) = {
        let cats = &host.hub_ref().catalogs;
        #[cfg(any(test, feature = "test-fixtures"))]
        let base_stats = cats.creature_base_stats_store_like_cpp.clone();
        #[cfg(not(any(test, feature = "test-fixtures")))]
        let base_stats: Option<std::sync::Arc<wow_data::CreatureBaseStatsStoreLikeCpp>> = None;
        (
            cats.creature_template_lifecycle_store_like_cpp()
                .and_then(|s| s.get(row.entry))
                .cloned(),
            base_stats,
            cats.spell_catalogs.pet_family_spell_store.clone(),
            cats.spell_catalogs.pet_default_spell_store.clone(),
            cats.spell_catalogs.pet_levelup_spell_store.clone(),
        )
    };
    let creature_family = template
        .as_ref()
        .map_or(0, |t| t.family.min(u32::from(u16::MAX)) as u16);

    let spawned = {
        let core = host.core();
        let Some(handle) = core.player_handle_like_cpp else {
            return;
        };
        let Some(manager_lock) = core.canonical_map_manager.as_ref() else {
            return;
        };
        let Ok(mut manager) = manager_lock.lock() else {
            return;
        };
        let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
            manager.player_residence_like_cpp(handle)
        else {
            return;
        };
        let Some(map_entry) = manager.find_map_mut(key.map_id, key.instance_id) else {
            return;
        };

        let pet_guid = ObjectGuid::create_world_object(
            HighGuid::Pet,
            0,
            player_guid.realm_id(),
            key.map_id as u16,
            0,
            row.entry,
            next_call_pet_low_guid(),
        );
        let mut pet = Pet::new(player_guid, pet_type_from_u8(row.pet_type));
        pet.creature_mut()
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(pet_guid);
        pet.creature_mut()
            .unit_mut()
            .world_mut()
            .object_mut()
            .set_entry(row.entry);
        if !row.name.is_empty() {
            pet.creature_mut()
                .unit_mut()
                .world_mut()
                .set_name(&row.name);
        }
        if pet
            .creature_mut()
            .unit_mut()
            .world_mut()
            .set_map(key.map_id, key.instance_id)
            .is_err()
        {
            return;
        }
        pet.creature_mut()
            .unit_mut()
            .world_mut()
            .relocate(spawn_pos);
        pet.creature_mut()
            .set_react_state(react_state_from_u8(row.react_state));
        pet.set_created_by_spell_id_like_cpp(row.created_by_spell);
        pet.set_specialization(row.specialization);

        init_pet_stats_and_spells_for_level_like_cpp(
            &mut pet,
            pet_level,
            &owner_snapshot,
            template.as_ref(),
            base_stats.as_deref(),
            family_spells.as_deref(),
            default_spells.as_deref(),
            levelup_spells.as_deref(),
            |_| xp_for_pet_level,
            true,
        );
        pet.set_pet_experience(row.exp);
        if row.cur_health > 0 {
            let max_hp = pet.creature().max_health();
            pet.creature_mut()
                .unit_mut()
                .set_health(u64::from(row.cur_health).min(max_hp));
        }
        if let Some(ci) = pet
            .creature_mut()
            .unit_mut()
            .subsystems_mut()
            .control
            .charm_info
            .as_mut()
        {
            ci.pet_number = row.pet_number;
        }
        for sp in loaded_spells {
            let _ = pet.learn_spell_like_cpp(sp.spell_id);
            if sp.active == wow_entities::ACT_ENABLED_LIKE_CPP {
                let _ = pet.toggle_autocast(sp.spell_id, true);
            }
        }
        let _ = pet.add_to_world_like_cpp();
        let spells_msg = build_pet_spells_message_for_pet_like_cpp(&pet, creature_family);
        let Ok(record) = MapObjectRecord::new_pet(pet) else {
            return;
        };
        if map_entry
            .map_mut()
            .add_map_object_record_to_map_like_cpp(record)
            .is_err()
        {
            return;
        }
        (pet_guid, spells_msg)
    };

    host.hub_mut()
        .attach_resummoned_player_pet_like_cpp(spawned.0);
    host.send_packet(&spawned.1);
}

#[allow(clippy::too_many_arguments)]
async fn handle_persist_and_init_pet_like_cpp<H: CreatureDamageHostLikeCpp>(
    host: &mut H,
    player_guid: ObjectGuid,
    pet_guid: ObjectGuid,
    pet_number: u32,
    entry: u32,
    pet_type: u8,
    created_by_spell: u32,
    slot: u8,
    level: u8,
) {
    let creature_family = resolve_pet_family_u16(host, entry);
    let snapshot = host
        .core()
        .with_canonical_pet_mut_like_cpp(pet_guid, |pet| {
            let creature = pet.creature();
            let unit = creature.unit();
            let power_type = if pet.pet_type() == PetType::Hunter {
                PowerType::Focus
            } else {
                PowerType::Mana
            };
            let row = CharacterPetPersistRowLikeCpp {
                pet_number,
                entry,
                owner_guid_low: player_guid.counter() as u64,
                model_id: unit.data().display_id.max(0) as u32,
                level: u16::from(level.max(1)),
                exp: pet.pet_experience(),
                react_state: creature.react_state() as u8,
                slot,
                name: unit.world().name().to_owned(),
                renamed: 0,
                cur_health: creature.current_health().min(u64::from(u32::MAX)) as u32,
                cur_mana: unit.get_power(power_type).max(0) as u32,
                abdata: String::new(),
                save_time: unix_now().max(0) as u32,
                created_by_spell,
                pet_type,
                specialization: pet.specialization(),
            };
            let spells: Vec<PetSpellPersistRowLikeCpp> = pet
                .spells()
                .iter()
                .map(|(&spell_id, state)| PetSpellPersistRowLikeCpp {
                    spell_id,
                    active: state.active as u8,
                })
                .collect();
            let msg = build_pet_spells_message_for_pet_like_cpp(pet, creature_family);
            (row, spells, msg)
        });
    let Some((row, spells, spells_msg)) = snapshot else {
        return;
    };

    // Persist `character_pet` + `pet_spell` strictly outside `MapManager` locks.
    if let Some(port) = host.core().directory.pet_stable_persistence.clone() {
        let _ = port.save_pet_like_cpp(row.clone()).await;
        if !spells.is_empty() {
            let _ = port.save_pet_spells_like_cpp(pet_number, spells).await;
        }
    }

    // Mirror into canonical `Player::PetStable` so in-session Call Pet / Stable works immediately.
    host.hub_mut().load_represented_pet_stable_rows_like_cpp(
        pet_number,
        [CharacterPetStableRowLikeCpp {
            pet_number: row.pet_number,
            creature_id: row.entry,
            display_id: row.model_id,
            level: level.max(1),
            experience: row.exp,
            react_state: row.react_state,
            slot: i16::from(row.slot),
            name: row.name,
            was_renamed: false,
            health: row.cur_health,
            mana: row.cur_mana,
            action_bar: row.abdata,
            last_save_time: row.save_time,
            created_by_spell_id: row.created_by_spell,
            pet_type: row.pet_type,
            specialization_id: row.specialization,
        }],
    );

    host.send_packet(&spells_msg);
}

#[allow(clippy::too_many_arguments)]
async fn handle_feed_pet_like_cpp<H: CreatureDamageHostLikeCpp>(
    host: &mut H,
    player_guid: ObjectGuid,
    pet_guid: ObjectGuid,
    food_item_guid: ObjectGuid,
    food_entry: u32,
    pet_level: i32,
    food_item_level: i32,
    trigger_spell_id: i32,
) {
    let Some(benefit_pct) = feed_pet_benefit_pct_like_cpp(pet_level, food_item_level) else {
        return;
    };

    // 1. Resolve food_type from ItemStatsStore or live `world.item_template_addon.FoodType`.
    let mut food_type = host
        .hub_ref()
        .catalogs
        .item_stats_store()
        .map_or(0, |s| s.food_type_like_cpp(food_entry));
    if food_type == 0
        && let Some(port) =
            LootSessionHostLikeCpp::item_template_addon_catalog_persistence_port_like_cpp(host)
        && let Ok(Some(db_food)) = port
            .load_item_template_addon_food_type_like_cpp(ItemTemplateAddonCatalogRequestLikeCpp {
                item_entry: food_entry,
            })
            .await
    {
        food_type = db_food;
    }

    // 2. Validate `Pet::HaveInDiet` (`Pet.cpp:1097-1113`).
    let pet_entry = host
        .core()
        .with_canonical_pet_mut_like_cpp(pet_guid, |pet| {
            pet.creature().is_alive().then_some(pet.creature().entry())
        })
        .flatten();
    let Some(pet_entry) = pet_entry else {
        return;
    };
    let template = host
        .hub_ref()
        .catalogs
        .creature_template_lifecycle_store_like_cpp()
        .and_then(|s| s.get(pet_entry))
        .cloned();
    let pet_food_mask = template.as_ref().and_then(|tpl| {
        host.hub_ref()
            .catalogs
            .spell_catalogs
            .pet_family_spell_store
            .as_ref()
            .and_then(|store| store.pet_food_mask_like_cpp(tpl.family))
    });
    if pet_food_mask.is_some() || food_type > 0 {
        if !Pet::have_in_diet_like_cpp(u32::from(food_type), template.is_some(), pet_food_mask) {
            return;
        }
    }

    // 3. Consume 1 food item from canonical Player inventory & publish UpdateObject.
    let consumed = host
        .core()
        .with_owned_player_mut_like_cpp(|player| {
            let inv = player.inventory_runtime_mut_like_cpp();
            let cur = inv.item_objects().get(&food_item_guid)?.count();
            if cur <= 1 {
                let slot = inv
                    .inventory_items()
                    .iter()
                    .find_map(|(&s, r)| (r.guid == food_item_guid).then_some(s));
                if let Some(s) = slot {
                    inv.remove_item_from_slot_like_cpp(s);
                }
                inv.remove_item_object_like_cpp(food_item_guid);
                Some((slot, 0u32, player.money()))
            } else if let Some(item) = inv.item_objects_mut().get_mut(&food_item_guid) {
                item.set_count(cur - 1);
                Some((None, cur - 1, player.money()))
            } else {
                None
            }
        })
        .flatten();
    let Some((cleared_slot, remaining_count, coinage)) = consumed else {
        return;
    };
    let map_id = host.core().player_map_id_like_cpp();
    if let Some(slot) = cleared_slot {
        host.send_packet(&UpdateObject::player_money_update(
            player_guid,
            map_id,
            coinage,
            Some((slot, ObjectGuid::EMPTY)),
        ));
    } else if remaining_count > 0 {
        host.send_packet(&UpdateObject::item_stack_count_update(
            food_item_guid,
            map_id,
            remaining_count,
        ));
    }

    // 4. Trigger `Feed Pet Effect` aura (`1539`) onto the pet (`SpellEffects.cpp:3521-3524`).
    let pet_update = host
        .core()
        .with_canonical_pet_mut_like_cpp(pet_guid, |pet| {
            let unit = pet.creature_mut().unit_mut();
            let max_hp = unit.data().max_health;
            let heal = (max_hp.saturating_mul(benefit_pct.max(0) as u64)) / 100;
            let next_hp = unit.data().health.saturating_add(heal).min(max_hp);
            unit.set_health(next_hp);
            let auras = &mut unit.subsystems_mut().auras;
            let slot = auras
                .runtime_applications_like_cpp()
                .values()
                .find(|a| a.spell_id == trigger_spell_id)
                .map(|a| a.slot)
                .unwrap_or_else(|| {
                    (0u8..64)
                        .find(|s| !auras.runtime_applications_like_cpp().contains_key(s))
                        .unwrap_or(0)
                });
            auras.insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
                spell_id: trigger_spell_id,
                difficulty_id: 0,
                caster_guid: player_guid,
                slot,
                duration_total: 10_000,
                duration_remaining: 10_000,
                stack_count: 1,
                aura_flags: 0x09,
                effect_mask: 1,
                aura_interrupt_flags: 0,
                aura_interrupt_flags2: 0,
                represented_effect: None,
                represented_amount: benefit_pct,
                represented_effect_amounts: Vec::new(),
                represented_misc_value: None,
                represented_multiplier: 1.0,
                applied_at: Instant::now(),
            });
            unit.values_update()
        });
    if let Some(unit_update) = pet_update
        && let Some(pkt) = wow_world_core::entity_update_bridge::unit_values_update_to_update_object(
            pet_guid,
            map_id,
            &unit_update,
        )
    {
        host.send_packet(&pkt);
    }
}

/// C++ `KillRewarder::_RewardXP` (`KillRewarder.cpp:166-168`): grant `100%` XP
/// solo or `50%` XP in a group to the player's active Hunter pet, scaling stats
/// and publishing `UpdateObject` + `SMSG_PET_SPELLS_MESSAGE` on pet level-up.
pub(crate) fn reward_active_pet_kill_xp_like_cpp<H: CreatureDamageHostLikeCpp>(
    host: &mut H,
    player_guid: ObjectGuid,
    base_xp: u32,
) {
    if base_xp == 0 {
        return;
    }
    let Some(pet_guid) = host.hub_ref().represented_pet_guid_like_cpp() else {
        return;
    };
    let in_group = host
        .current_group_member_guids_for_tap_like_cpp(player_guid)
        .len()
        > 1;
    let pet_xp = if in_group { base_xp / 2 } else { base_xp };
    if pet_xp == 0 {
        return;
    }

    let owner_level = host.hub_ref().player_level_like_cpp().max(1);
    let owner_snapshot = host
        .core()
        .canonical_player_snapshot_like_cpp(OwnerGuardianStatSnapshotLikeCpp::from_player)
        .unwrap_or_default();
    let (base_stats, family_spells, default_spells, levelup_spells, tpl_store) = {
        let cats = &host.hub_ref().catalogs;
        #[cfg(any(test, feature = "test-fixtures"))]
        let base_stats = cats.creature_base_stats_store_like_cpp.clone();
        #[cfg(not(any(test, feature = "test-fixtures")))]
        let base_stats: Option<std::sync::Arc<wow_data::CreatureBaseStatsStoreLikeCpp>> = None;
        (
            base_stats,
            cats.spell_catalogs.pet_family_spell_store.clone(),
            cats.spell_catalogs.pet_default_spell_store.clone(),
            cats.spell_catalogs.pet_levelup_spell_store.clone(),
            cats.creature_template_lifecycle_store_like_cpp().cloned(),
        )
    };
    let mut xp_by_level = [None; 81];
    let _ = host.core().with_owned_player_like_cpp(|player| {
        for (lvl, slot) in xp_by_level.iter_mut().enumerate().skip(1) {
            *slot = player.player_xp_for_level_like_cpp(lvl as u8);
        }
    });
    #[cfg(any(test, feature = "test-fixtures"))]
    if let Some(table) = host.hub_ref().catalogs.player_xp_table.as_ref() {
        for (lvl, slot) in xp_by_level.iter_mut().enumerate().skip(1) {
            if slot.is_none() {
                *slot = table.get(lvl).copied();
            }
        }
    }
    let xp_for_level = |lvl: u8| {
        xp_by_level
            .get(usize::from(lvl))
            .copied()
            .flatten()
            .unwrap_or_else(|| u32::from(lvl.max(1)).saturating_mul(400))
    };

    let result = host
        .core()
        .with_canonical_pet_mut_like_cpp(pet_guid, |pet| {
            let outcome = pet.give_pet_xp_like_cpp(pet_xp, 80, owner_level, xp_for_level);
            if !outcome.accepted {
                return None;
            }
            let mut spells_msg = None;
            if outcome.levels_gained > 0 {
                let entry = pet.creature().entry();
                let tpl = tpl_store.as_deref().and_then(|s| s.get(entry));
                let family = tpl.map_or(0, |t| t.family.min(u32::from(u16::MAX)) as u16);
                let new_level = pet.creature().level();
                init_pet_stats_and_spells_for_level_like_cpp(
                    pet,
                    new_level,
                    &owner_snapshot,
                    tpl,
                    base_stats.as_deref(),
                    family_spells.as_deref(),
                    default_spells.as_deref(),
                    levelup_spells.as_deref(),
                    xp_for_level,
                    false,
                );
                spells_msg = Some(build_pet_spells_message_for_pet_like_cpp(pet, family));
            }
            Some((pet.creature().unit().values_update(), spells_msg))
        });

    if let Some(Some((unit_update, spells_msg))) = result {
        let map_id = host.core().player_map_id_like_cpp();
        if let Some(pkt) = wow_world_core::entity_update_bridge::unit_values_update_to_update_object(
            pet_guid,
            map_id,
            &unit_update,
        ) {
            host.send_packet(&pkt);
        }
        if let Some(msg) = spells_msg {
            host.send_packet(&msg);
        }
    }
}
