// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Ordered death-triggered quest failure and its SpellArea callbacks.

use std::collections::BTreeSet;

use wow_data::{
    SPELL_AREA_FLAG_AUTOCAST_LIKE_CPP, SPELL_AREA_FLAG_AUTOREMOVE_LIKE_CPP,
    SPELL_AREA_FLAG_IGNORE_AUTOCAST_ON_QUEST_STATUS_CHANGE_LIKE_CPP, SpellAreaLikeCpp,
};
use wow_world_entities::{CorpseHostLikeCpp, ResurrectionOperationCatalogs};
use wow_world_quest::QuestSessionHostLikeCpp;

/// Source Player.cpp:14928–14997. Each slot is read after all preceding
/// quest callbacks and item removals have finished; triggered casts can
/// change the next slot, the current quest's slot, or the Player's life state.
pub async fn fail_quests_with_flag_like_cpp<H>(
    host: &mut H,
    catalogs: ResurrectionOperationCatalogs<'_>,
    flag: u32,
) -> Result<(), &'static str>
where
    H: QuestSessionHostLikeCpp
        + CorpseHostLikeCpp
        + wow_world_inventory::ItemSessionHostLikeCpp
        + wow_world_spell::PlayerCastHostLikeCpp,
{
    let handle = host
        .core()
        .player_handle_like_cpp
        .ok_or("Quest failure owner is unavailable")?;
    let store = host
        .hub_ref()
        .catalogs
        .quests
        .store
        .clone()
        .ok_or("Quest failure catalog is unavailable")?;
    for slot in 0..wow_world_quest::MAX_QUEST_LOG_SIZE_LIKE_CPP {
        let quest_id = host
            .core()
            .with_owned_player_like_cpp(|player| {
                player.quest_slot_quest_id_like_cpp(slot as u8).unwrap_or(0)
            })
            .ok_or("Quest failure Player is unavailable")?;
        let Some(quest) = store.get(quest_id).filter(|quest| quest.flags & flag != 0) else {
            continue;
        };
        if !wow_world_quest::begin_native_quest_failure_like_cpp(host, quest)? {
            continue;
        }
        send_quest_update_like_cpp(host, catalogs, quest_id).await?;
        wow_world_quest::finish_native_quest_failure_like_cpp(host, quest)?;
        let items = quest
            .objectives
            .iter()
            .filter(|objective| {
                objective.obj_type == wow_constants::quest::QUEST_OBJECTIVE_ITEM_LIKE_CPP
            })
            .map(|objective| (objective.object_id as u32, objective.amount as u32))
            .chain(
                quest
                    .item_drop
                    .iter()
                    .copied()
                    .zip(quest.item_drop_quantity.iter().copied())
                    .filter(|(_, count)| *count != 0),
            );
        for (entry, count) in items {
            let bound = host
                .hub_ref()
                .catalogs
                .item_storage_template(entry)
                .is_some_and(|item| item.bonding == wow_constants::ItemBondingType::Quest);
            if bound {
                wow_world_inventory::destroy_quest_item_count_like_cpp(host, entry, count).await?;
                if host.core().player_handle_like_cpp != Some(handle)
                    || host
                        .core()
                        .with_owned_player_like_cpp(|player| player.guid())
                        != Some(handle.guid())
                {
                    return Err("Quest failure Player incarnation changed during item removal");
                }
            }
        }
    }
    Ok(())
}

fn spell_area_quest_status_like_cpp<H: QuestSessionHostLikeCpp>(
    host: &H,
    quest_id: u32,
    require_status_authority: bool,
) -> Option<u8> {
    if require_status_authority {
        return wow_world_quest::represented_spell_area_quest_status_like_cpp(host, quest_id);
    }
    let state = host.player_quest_gameplay_snapshot_like_cpp()?;
    if state.rewarded_quest_ids_like_cpp().contains(&quest_id)
        && host
            .hub_ref()
            .catalogs
            .represented_quest_can_increase_rewarded_counters_like_cpp(quest_id)
            .unwrap_or(true)
    {
        return Some(wow_constants::quest::QUEST_STATUS_REWARDED_LIKE_CPP);
    }
    Some(
        state
            .statuses_like_cpp()
            .get(&quest_id)
            .map(|quest| quest.status)
            .unwrap_or(wow_constants::quest::QUEST_STATUS_NONE_LIKE_CPP),
    )
}

/// Source SpellMgr.cpp:713–811. Missing battleground/battlefield owners are
/// retained as errors rather than interpreted as a successful requirement.
fn spell_area_fits<H: QuestSessionHostLikeCpp>(
    host: &H,
    area: &SpellAreaLikeCpp,
    zone: u32,
    sub_area: u32,
    require_status_authority: bool,
) -> Result<bool, &'static str> {
    let (gender, race, battleground) = host
        .core()
        .with_owned_player_like_cpp(|player| {
            (
                player.data().native_sex,
                player.race_like_cpp(),
                player.battleground_instance_id_like_cpp(),
            )
        })
        .ok_or("SpellArea Player is unavailable")?;
    if area.gender != wow_data::GENDER_NONE_LIKE_CPP && area.gender != gender {
        return Ok(false);
    }
    if area.race_mask != 0
        && area.race_mask & wow_data::skill::race_mask_for_race_like_cpp(race) as u64 == 0
    {
        return Ok(false);
    }
    if area.area_id != 0 && area.area_id != zone && area.area_id != sub_area {
        return Ok(false);
    }
    for (quest, mask) in [
        (area.quest_start, area.quest_start_status),
        (area.quest_end, area.quest_end_status),
    ] {
        if quest != 0 {
            let status = spell_area_quest_status_like_cpp(host, quest, require_status_authority)
                .ok_or("SpellArea quest authority is unavailable")?;
            if (1_u32
                .checked_shl(u32::from(status))
                .ok_or("Invalid SpellArea quest status")?
                & mask)
                == 0
            {
                return Ok(false);
            }
        }
    }
    if area.aura_spell != 0 {
        let spell = area
            .aura_spell
            .checked_abs()
            .ok_or("Invalid SpellArea aura key")?;
        let present = host
            .hub_ref()
            .player_has_visible_aura_spell_like_cpp(spell)
            .ok_or("SpellArea aura authority is unavailable")?;
        if present != (area.aura_spell > 0) {
            return Ok(false);
        }
    }
    if battleground.is_some() {
        return Err("SpellArea battleground spell admission is unavailable");
    }
    if matches!(area.spell_id, 91604 | 56618 | 56617 | 57940 | 58045 | 74411) {
        return Err("SpellArea battlefield requirement owner is unavailable");
    }
    Ok(true)
}

async fn cast_spell_area_auras_like_cpp<H>(
    host: &mut H,
    catalogs: ResurrectionOperationCatalogs<'_>,
    zone: u32,
    sub_area: u32,
    lookup_area: u32,
) -> Result<(), &'static str>
where
    H: QuestSessionHostLikeCpp + CorpseHostLikeCpp + wow_world_spell::PlayerCastHostLikeCpp,
{
    let handle = host
        .core()
        .player_handle_like_cpp
        .ok_or("SpellArea aura owner is unavailable")?;
    let rows = {
        let hub = host.hub_ref();
        let local = hub
            .player_world_local_state_like_cpp()
            .ok_or("SpellArea world state is unavailable")?;
        if !local.has_zone_area_authority_like_cpp() {
            return Err("SpellArea zone and area authority is unavailable");
        }
        let store = hub
            .catalogs
            .spell_catalogs
            .spell_area_store
            .as_ref()
            .ok_or("SpellArea catalog is unavailable")?;
        store.spell_area_for_area_map_bounds_like_cpp(lookup_area)
    };
    let mut casts = BTreeSet::new();
    for row in rows {
        if row.flags & SPELL_AREA_FLAG_AUTOCAST_LIKE_CPP != 0
            && spell_area_fits(host, row, zone, sub_area, false)?
            && !host
                .hub_ref()
                .player_has_visible_aura_spell_like_cpp(row.spell_id as i32)
                .ok_or("SpellArea aura authority is unavailable")?
        {
            casts.insert(row.spell_id);
        }
    }
    for spell in casts {
        Box::pin(wow_world_spell::execute_server_triggered_spell_like_cpp(
            host,
            catalogs.item_guid_generator,
            catalogs.creature_spawns,
            i32::try_from(spell).map_err(|_| "Invalid SpellArea spell key")?,
            handle.guid(),
            wow_entities::SpellCastMetadata {
                cast_flags: 1,
                trigger_cast_flags_like_cpp: wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP,
                ..Default::default()
            },
        ))
        .await?;
        if host.core().player_handle_like_cpp != Some(handle)
            || host
                .core()
                .with_owned_player_like_cpp(|player| player.guid())
                != Some(handle.guid())
        {
            return Err("SpellArea Player incarnation changed during cast");
        }
    }
    Ok(())
}

/// C++ `Player::UpdateZoneDependentAuras`: autocast every eligible spell-area
/// row for the current zone that is not already present.
pub async fn update_zone_dependent_auras_like_cpp<H>(
    host: &mut H,
    catalogs: ResurrectionOperationCatalogs<'_>,
) -> Result<(), &'static str>
where
    H: QuestSessionHostLikeCpp + CorpseHostLikeCpp + wow_world_spell::PlayerCastHostLikeCpp,
{
    let zone = host
        .hub_ref()
        .player_world_local_state_like_cpp()
        .ok_or("Zone aura world state is unavailable")?
        .zone_area_like_cpp()
        .0;
    cast_spell_area_auras_like_cpp(host, catalogs, zone, 0, zone).await
}

const SPELL_ATTR4_ONLY_FLYING_AREAS_LIKE_CPP: u32 = 0x0400_0000;
const SPELL_ATTR6_NOT_IN_RAID_INSTANCES_LIKE_CPP: u32 = 0x0000_0800;
const SPELL_ATTR8_REMOVE_OUTSIDE_DUNGEONS_AND_RAIDS_LIKE_CPP: u32 = 0x0000_0004;
const SPELL_ATTR8_NOT_IN_BATTLEGROUND_LIKE_CPP: u32 = 0x1000_0000;
const SPELL_AURA_MOUNT_RESTRICTIONS_LIKE_CPP: i32 = 336;
const AREA_MOUNT_FLAG_ALLOW_FLYING_MOUNTS_LIKE_CPP: u32 = 0x02;

/// C++ `SpellInfo::CheckLocation` (`SpellInfo.cpp:1970-2052`) evaluated for
/// `Player::UpdateAreaDependentAuras` (`Player.cpp:24981-24999`).
fn spell_passes_check_location_like_cpp<H: QuestSessionHostLikeCpp>(
    host: &H,
    spell_id: i32,
    map_id: u32,
    zone: u32,
    area: u32,
    difficulty_id: u8,
    mount_restriction_flags: Option<u32>,
) -> Result<bool, &'static str> {
    let hub = host.hub_ref();
    if let Some(spell_store) = hub.catalogs.spell_catalogs.spell_store.as_deref() {
        let required_areas_id = spell_store.required_areas_id_like_cpp(spell_id);
        if required_areas_id > 0 {
            let in_area_group = hub
                .catalogs
                .area_table_store
                .as_deref()
                .is_some_and(|areas| areas.is_in_area_group_like_cpp(required_areas_id, area));
            if !in_area_group {
                return Ok(false);
            }
        }

        if let Some(attrs) = spell_store.misc_attributes_for_difficulty_like_cpp(
            spell_id,
            difficulty_id,
            hub.catalogs.difficulty_store.as_deref(),
        ) {
            if attrs[4] & SPELL_ATTR4_ONLY_FLYING_AREAS_LIKE_CPP != 0 {
                let mount_flags = match mount_restriction_flags {
                    Some(flags) => flags,
                    None => hub
                        .catalogs
                        .area_table_store
                        .as_deref()
                        .and_then(|areas| areas.get(area))
                        .map_or(0, |entry| entry.mount_flags as u32),
                };
                if mount_flags & AREA_MOUNT_FLAG_ALLOW_FLYING_MOUNTS_LIKE_CPP == 0 {
                    return Ok(false);
                }
            }

            if attrs[6] & SPELL_ATTR6_NOT_IN_RAID_INSTANCES_LIKE_CPP != 0 {
                let map_entry = hub
                    .catalogs
                    .maps
                    .store
                    .as_deref()
                    .and_then(|maps| maps.get(map_id));
                if map_entry.is_none_or(|entry| entry.is_raid()) {
                    return Ok(false);
                }
            }

            if attrs[8] & SPELL_ATTR8_REMOVE_OUTSIDE_DUNGEONS_AND_RAIDS_LIKE_CPP != 0 {
                let map_entry = hub
                    .catalogs
                    .maps
                    .store
                    .as_deref()
                    .and_then(|maps| maps.get(map_id));
                if map_entry.is_none_or(|entry| !entry.is_dungeon()) {
                    return Ok(false);
                }
            }

            if attrs[8] & SPELL_ATTR8_NOT_IN_BATTLEGROUND_LIKE_CPP != 0 {
                let map_entry = hub
                    .catalogs
                    .maps
                    .store
                    .as_deref()
                    .and_then(|maps| maps.get(map_id));
                if map_entry.is_none_or(|entry| entry.is_battleground()) {
                    return Ok(false);
                }
            }
        }
    }

    if let (Ok(spell_id_u32), Some(spell_area_store)) = (
        u32::try_from(spell_id),
        hub.catalogs.spell_catalogs.spell_area_store.as_deref(),
    ) {
        let bounds = spell_area_store.spell_area_map_bounds_like_cpp(spell_id_u32);
        if !bounds.is_empty() {
            for row in bounds {
                if spell_area_fits(host, row, zone, area, false)? {
                    return Ok(true);
                }
            }
            return Ok(false);
        }
    }

    Ok(true)
}

/// C++ `Player::UpdateAreaDependentAuras` (`Player.cpp:24981-24999`):
/// removes owned auras failing `SpellInfo::CheckLocation` before autocasting
/// eligible subzone `spell_area` rows.
pub async fn update_area_dependent_auras_like_cpp<H>(
    host: &mut H,
    catalogs: ResurrectionOperationCatalogs<'_>,
) -> Result<(), &'static str>
where
    H: QuestSessionHostLikeCpp + CorpseHostLikeCpp + wow_world_spell::PlayerCastHostLikeCpp,
{
    let (zone, area, map_id, difficulty_id) = {
        let hub = host.hub_ref();
        let local = hub
            .player_world_local_state_like_cpp()
            .ok_or("Area aura world state is unavailable")?;
        if !local.has_zone_area_authority_like_cpp() {
            return Err("Area aura zone and area authority is unavailable");
        }
        let (zone, area) = local.zone_area_like_cpp();
        (
            zone,
            area,
            u32::from(host.core().player_map_id_like_cpp()),
            host.core().current_map_difficulty_id_like_cpp(),
        )
    };

    let removals = {
        let hub = host.hub_ref();
        let mut active_spells = BTreeSet::new();
        let mut mount_restriction_flags: Option<u32> = None;
        if let Some(visible_auras) = hub.resolved_player_visible_auras_like_cpp() {
            let spell_store = hub.catalogs.spell_catalogs.spell_store.as_deref();
            for aura in visible_auras.values() {
                if aura.spell_id > 0 {
                    active_spells.insert(aura.spell_id);
                    if let Some(spell) = spell_store.and_then(|store| store.get(aura.spell_id)) {
                        for effect in spell.effects() {
                            if effect.effect_aura == SPELL_AURA_MOUNT_RESTRICTIONS_LIKE_CPP {
                                *mount_restriction_flags.get_or_insert(0) |=
                                    effect.effect_misc_value_1 as u32;
                            }
                        }
                    }
                }
            }
        }
        let mut removals = BTreeSet::new();
        for spell_id in active_spells {
            if !spell_passes_check_location_like_cpp(
                host,
                spell_id,
                map_id,
                zone,
                area,
                difficulty_id,
                mount_restriction_flags,
            )? {
                removals.insert(spell_id);
            }
        }
        removals
    };

    for spell_id in removals {
        let _ = wow_world_spell::remove_represented_auras_due_to_spell_like_cpp(host, spell_id);
    }

    cast_spell_area_auras_like_cpp(host, catalogs, zone, area, area).await
}

/// C++ `Player::UpdateQuestObjectiveProgress` (`Player.cpp:16336-16340`):
/// runs `UpdateZoneDependentAuras` followed by `UpdateAreaDependentAuras`,
/// logging any failure without aborting the second pass.
pub async fn update_zone_and_area_dependent_auras_like_cpp<H>(
    host: &mut H,
    catalogs: ResurrectionOperationCatalogs<'_>,
) where
    H: QuestSessionHostLikeCpp + CorpseHostLikeCpp + wow_world_spell::PlayerCastHostLikeCpp,
{
    if let Err(reason) = update_zone_dependent_auras_like_cpp(host, catalogs).await {
        tracing::warn!(
            account = host.core().account_id,
            reason,
            "Quest objective zone aura update failed"
        );
    }
    if let Err(reason) = update_area_dependent_auras_like_cpp(host, catalogs).await {
        tracing::warn!(
            account = host.core().account_id,
            reason,
            "Quest objective area aura update failed"
        );
    }
}

/// Source Player.cpp:15626–15672. Freeze the sets for this one quest, run
/// complete casts in ascending spell order, then remove and refresh visibility.
/// The caller must await this before looking up the next live quest-log slot.
pub async fn send_quest_update_like_cpp<H>(
    host: &mut H,
    catalogs: ResurrectionOperationCatalogs<'_>,
    quest_id: u32,
) -> Result<(), &'static str>
where
    H: QuestSessionHostLikeCpp + CorpseHostLikeCpp + wow_world_spell::PlayerCastHostLikeCpp,
{
    let handle = host
        .core()
        .player_handle_like_cpp
        .ok_or("Quest update owner is unavailable")?;
    let (casts, removals) = {
        let hub = host.hub_ref();
        let store = hub
            .catalogs
            .spell_catalogs
            .spell_area_store
            .as_ref()
            .ok_or("Quest update SpellArea catalog is unavailable")?;
        let rows = store.spell_area_for_quest_map_bounds_like_cpp(quest_id);
        let mut casts = BTreeSet::new();
        let mut removals = BTreeSet::new();
        if !rows.is_empty() {
            let local = hub
                .player_world_local_state_like_cpp()
                .ok_or("Quest update world state is unavailable")?;
            if !local.has_zone_area_authority_like_cpp() {
                return Err("Quest update zone and area authority is unavailable");
            }
            let (zone, area) = local.zone_area_like_cpp();
            for row in rows {
                let fits = spell_area_fits(host, row, zone, area, true)?;
                if row.flags & SPELL_AREA_FLAG_AUTOREMOVE_LIKE_CPP != 0 && !fits {
                    removals.insert(row.spell_id);
                } else if row.flags & SPELL_AREA_FLAG_AUTOCAST_LIKE_CPP != 0
                    && row.flags & SPELL_AREA_FLAG_IGNORE_AUTOCAST_ON_QUEST_STATUS_CHANGE_LIKE_CPP
                        == 0
                    && fits
                {
                    casts.insert(row.spell_id);
                }
            }
        }
        removals.retain(|spell| !casts.contains(spell));
        (casts, removals)
    };
    for spell in casts {
        let spell = i32::try_from(spell).map_err(|_| "Invalid quest update spell key")?;
        if !host
            .hub_ref()
            .player_has_visible_aura_spell_like_cpp(spell)
            .ok_or("Quest update aura authority is unavailable")?
        {
            // The generic executor also reports missing native routes and
            // metadata through Result. Retain those failures under the death
            // operation instead of treating an unavailable cast as executed.
            // Ordinary pre-go rejections already return Ok after their failure
            // publication (execution_session/execution.rs:235–260).
            Box::pin(wow_world_spell::execute_server_triggered_spell_like_cpp(
                host,
                catalogs.item_guid_generator,
                catalogs.creature_spawns,
                spell,
                handle.guid(),
                wow_entities::SpellCastMetadata {
                    cast_flags: 1,
                    trigger_cast_flags_like_cpp: wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP,
                    ..Default::default()
                },
            ))
            .await?;
            if host.core().player_handle_like_cpp != Some(handle)
                || host
                    .core()
                    .with_owned_player_like_cpp(|player| player.guid())
                    != Some(handle.guid())
            {
                return Err("Quest update Player incarnation changed during cast");
            }
        }
    }
    for spell in removals {
        host.remove_auras_due_to_spell_like_cpp(
            i32::try_from(spell).map_err(|_| "Invalid quest update removal key")?,
        )?;
    }
    host.update_visible_gameobjects_or_spell_clicks_like_cpp();
    Ok(())
}

/// Best-effort C++ `Player::SendQuestUpdate(questId)` (`Player.cpp:15624-15673`)
/// for `QuestComplete` and `QuestReward` status transitions.
///
/// Evaluates `spell_area_for_quest_map_bounds_like_cpp(quest_id)` when a
/// `SpellAreaStoreLikeCpp` and zone/area authority are present, autocasting
/// newly-fitting `SPELL_AREA_FLAG_AUTOCAST` spells (skipping
/// `SPELL_AREA_FLAG_IGNORE_AUTOCAST_ON_QUEST_STATUS_CHANGE`) and removing
/// non-fitting `SPELL_AREA_FLAG_AUTOREMOVE` auras, then refreshes visible
/// GameObjects/SpellClicks when requested.
pub async fn send_quest_update_for_status_change_like_cpp<H>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    quest_id: u32,
    refresh_visible_objects: bool,
) where
    H: QuestSessionHostLikeCpp + CorpseHostLikeCpp + wow_world_spell::PlayerCastHostLikeCpp,
{
    let Some(handle) = host.core().player_handle_like_cpp else {
        if refresh_visible_objects {
            let _ = host.update_visible_gameobjects_or_spell_clicks_like_cpp();
        }
        return;
    };
    let (casts, removals) = {
        let hub = host.hub_ref();
        let mut casts = BTreeSet::new();
        let mut removals = BTreeSet::new();
        if let Some(store) = hub.catalogs.spell_catalogs.spell_area_store.as_ref() {
            let rows = store.spell_area_for_quest_map_bounds_like_cpp(quest_id);
            if !rows.is_empty()
                && let Some(local) = hub.player_world_local_state_like_cpp()
                && local.has_zone_area_authority_like_cpp()
            {
                let (zone, area) = local.zone_area_like_cpp();
                for row in rows {
                    let Ok(fits) = spell_area_fits(host, row, zone, area, false) else {
                        continue;
                    };
                    if row.flags & SPELL_AREA_FLAG_AUTOREMOVE_LIKE_CPP != 0 && !fits {
                        removals.insert(row.spell_id);
                    } else if row.flags & SPELL_AREA_FLAG_AUTOCAST_LIKE_CPP != 0
                        && row.flags
                            & SPELL_AREA_FLAG_IGNORE_AUTOCAST_ON_QUEST_STATUS_CHANGE_LIKE_CPP
                            == 0
                        && fits
                    {
                        casts.insert(row.spell_id);
                    }
                }
            }
        }
        removals.retain(|spell| !casts.contains(spell));
        (casts, removals)
    };
    let default_spawns = wow_world_entities::CreatureSpawnCatalogsLikeCpp::empty_like_cpp();
    let owned_spawns = host.split_spell_state_ref().0.creature_spawns.clone();
    let creature_spawns = owned_spawns.as_deref().unwrap_or(&default_spawns);
    for spell in casts {
        let Ok(spell) = i32::try_from(spell) else {
            continue;
        };
        if host
            .hub_ref()
            .player_has_visible_aura_spell_like_cpp(spell)
            .unwrap_or(false)
        {
            continue;
        }
        let _ = Box::pin(wow_world_spell::execute_server_triggered_spell_like_cpp(
            host,
            item_guid_generator,
            creature_spawns,
            spell,
            handle.guid(),
            wow_entities::SpellCastMetadata {
                cast_flags: 1,
                trigger_cast_flags_like_cpp: wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP,
                ..Default::default()
            },
        ))
        .await;
    }
    for spell in removals {
        if let Ok(spell) = i32::try_from(spell) {
            if host.remove_auras_due_to_spell_like_cpp(spell).is_err() {
                let _ =
                    wow_world_spell::remove_represented_auras_due_to_spell_like_cpp(host, spell);
            }
        }
    }
    if refresh_visible_objects {
        let _ = host.update_visible_gameobjects_or_spell_clicks_like_cpp();
    }
}

/// C++ `Player::RewardQuest` `RewardMailTemplateId` (`Player.cpp:14796-14805` ->
/// `MailDraft::SendMailTo`, `Mail.cpp:105-285`): generates template items from
/// `LootTemplates_Mail`, persists atomically through
/// `PlayerMailPersistencePortLikeCpp` when installed (commit-before-apply),
/// attaches the mail + items onto the canonical `Player`, and sends
/// `SMSG_NOTIFY_RECEIVED_MAIL` on the realm socket.
async fn send_quest_reward_mail_like_cpp<H>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    quest: &wow_data::quest::QuestTemplate,
    quest_giver_guid: wow_core::ObjectGuid,
) where
    H: QuestSessionHostLikeCpp,
{
    if quest.reward_mail_template_id == 0 {
        return;
    }
    let Ok(mail_template_id) = u16::try_from(quest.reward_mail_template_id) else {
        tracing::warn!(
            quest_id = quest.id,
            mail_template_id = quest.reward_mail_template_id,
            "Quest reward mail template id exceeds u16 range"
        );
        return;
    };
    let Some(receiver_guid) = host.player_guid() else {
        return;
    };

    let sender = if quest.reward_mail_sender_entry != 0 {
        crate::MailSenderLikeCpp::from_creature(quest.reward_mail_sender_entry)
    } else if quest_giver_guid.is_game_object() {
        crate::MailSenderLikeCpp::from_gameobject(quest_giver_guid.entry())
    } else if quest_giver_guid.is_player() {
        crate::MailSenderLikeCpp::from_player(
            quest_giver_guid.counter().max(0) as u64,
            wow_constants::mail::mail_stationery::MAIL_STATIONERY_DEFAULT,
        )
    } else if quest_giver_guid.is_any_type_creature() {
        crate::MailSenderLikeCpp::from_creature(quest_giver_guid.entry())
    } else {
        crate::MailSenderLikeCpp::from_player(
            0,
            wow_constants::mail::mail_stationery::MAIL_STATIONERY_DEFAULT,
        )
    };

    let mut draft = crate::MailDraftLikeCpp::from_template(mail_template_id);
    draft.prepare_items_like_cpp(
        host.hub_ref().catalogs,
        host.core().realm_id(),
        receiver_guid,
        item_guid_generator,
    );

    let mail_port = host.lifecycle().player_mail_persistence_port_like_cpp();
    if let Err(reason) = draft
        .send_mail_to_like_cpp(
            receiver_guid,
            sender,
            wow_constants::mail::mail_check_mask::MAIL_CHECK_MASK_HAS_BODY,
            u64::from(quest.reward_mail_delay_secs),
            mail_port.as_ref(),
            |_receiver_guid, record, items, notify_delay_secs| {
                let delivered = host
                    .core()
                    .with_owned_player_mut_like_cpp(|player| {
                        for item in items {
                            let item_guid = item.object().guid().counter() as u64;
                            player.add_mail_item_like_cpp(item_guid, item);
                        }
                        player.add_mail_like_cpp(record);
                    })
                    .is_some();
                if delivered {
                    host.core()
                        .packet_publication_access_like_cpp()
                        .send_packet_realm(&wow_packet::packets::mail::NotifyReceivedMail {
                            delay: notify_delay_secs,
                        });
                }
                delivered
            },
        )
        .await
    {
        tracing::warn!(
            account = host.core().account_id,
            quest_id = quest.id,
            mail_template_id,
            reason,
            "Quest reward mail persistence failed; canonical inbox left unchanged"
        );
    }
}

/// C++ `Player::RewardQuest` post-commit mail, spell & quest-update sequence
/// (`Player.cpp:14796-14880`): dispatches `RewardMailTemplateId`, casts
/// `RewardSpell` / `RewardDisplaySpell`, then runs `SendQuestUpdate(quest.id)`
/// (`spell_area` quest-status aura re-evaluation +
/// `UpdateVisibleGameobjectsOrSpellClicks`).
pub async fn finish_quest_reward_spells_and_update_like_cpp<H>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    quest: &wow_data::quest::QuestTemplate,
    quest_giver_guid: wow_core::ObjectGuid,
) where
    H: QuestSessionHostLikeCpp + CorpseHostLikeCpp + wow_world_spell::PlayerCastHostLikeCpp,
{
    send_quest_reward_mail_like_cpp(host, item_guid_generator, quest, quest_giver_guid).await;
    wow_world_spell::execute_quest_reward_spells_like_cpp(
        host,
        item_guid_generator,
        quest,
        quest_giver_guid,
    )
    .await;
    send_quest_update_for_status_change_like_cpp(host, item_guid_generator, quest.id, true).await;
}

/// Complete post-pass side effects after `QuestObjectiveProgressCx` finishes:
/// `Player::SendQuestUpdate` `spell_area` aura refresh for completed quests,
/// live reward spells + `SendQuestUpdate` for tracking-event auto-rewarded
/// quests, deferred visible GameObject/SpellClick refresh, phase shift update,
/// and zone/area-dependent aura refresh.
#[allow(clippy::too_many_arguments)]
pub async fn finish_quest_objective_post_pass_like_cpp<H>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    completed_quest_ids: &[u32],
    auto_rewarded_quests: &[(wow_data::quest::QuestTemplate, wow_core::ObjectGuid)],
    completion_state_changed: bool,
    completion_state_refreshed: bool,
    update_phase_shift: bool,
    update_zone_auras: bool,
) where
    H: QuestSessionHostLikeCpp + CorpseHostLikeCpp + wow_world_spell::PlayerCastHostLikeCpp,
{
    for &quest_id in completed_quest_ids {
        // Visibility refresh for the newly completed quest already ran inside
        // `complete_represented_quest_after_objective_like_cpp`; run the
        // `spell_area` quest-status aura re-evaluation here.
        send_quest_update_for_status_change_like_cpp(host, item_guid_generator, quest_id, false)
            .await;
    }
    for (quest, quest_giver_guid) in auto_rewarded_quests {
        finish_quest_reward_spells_and_update_like_cpp(
            host,
            item_guid_generator,
            quest,
            *quest_giver_guid,
        )
        .await;
    }
    if completion_state_changed && !completion_state_refreshed {
        let _ = host.update_visible_gameobjects_or_spell_clicks_like_cpp();
    }
    if update_phase_shift {
        match wow_world_quest::update_phase_shift_on_condition_change_like_cpp(host) {
            Ok((phase_shift, true)) => {
                if let Some(player_guid) = host.player_guid() {
                    match wow_world_core::phasing::phase_shift_change_for_player_like_cpp(
                        player_guid,
                        &phase_shift,
                    ) {
                        Ok(packet) => {
                            host.send_packet(&packet);
                            if let Some(cs) = host.split_spell_state_ref().0.creature_spawns.clone()
                            {
                                host.force_update_visibility_with_catalogs_like_cpp(cs.as_ref())
                                    .await;
                            } else {
                                tracing::warn!(
                                    account = host.core().account_id,
                                    "Quest objective phase visibility catalogs are unavailable"
                                );
                            }
                        }
                        Err(error) => tracing::warn!(
                            account = host.core().account_id,
                            ?error,
                            "Quest objective phase packet build failed"
                        ),
                    }
                }
            }
            Ok(_) => {}
            Err(reason) => tracing::warn!(
                account = host.core().account_id,
                reason,
                "Quest objective phase update failed"
            ),
        }
    }
    if update_zone_auras {
        if let Some(cs) = host.split_spell_state_ref().0.creature_spawns.clone() {
            let catalogs = ResurrectionOperationCatalogs {
                item_guid_generator,
                creature_spawns: cs.as_ref(),
                graveyards: None,
            };
            update_zone_and_area_dependent_auras_like_cpp(host, catalogs).await;
        } else {
            tracing::warn!(
                account = host.core().account_id,
                "Quest objective zone aura catalogs are unavailable"
            );
        }
    }
}
