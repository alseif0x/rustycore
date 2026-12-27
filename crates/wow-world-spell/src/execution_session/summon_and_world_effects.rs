// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.28 WotLK 3.4.3 pet summon/tame, threat redirect, rune
//! activation, quest-start, game-event, and GameObject activation spell effects
//! (`SpellEffects.cpp`, L3 / L19 / #48):
//! - `SPELL_EFFECT_TAME_CREATURE` (`55`, `SpellEffects.cpp:2527-2580`)
//! - `SPELL_EFFECT_SUMMON_PET` (`56`, `SpellEffects.cpp:2582-2670`)
//! - `SPELL_EFFECT_SEND_EVENT` (`61`, `SpellEffects.cpp:1104-1140`)
//! - `SPELL_EFFECT_ACTIVATE_OBJECT` (`86`, `SpellEffects.cpp:3323-3334`, `GameObject.cpp:2322-2380`)
//! - `SPELL_EFFECT_REDIRECT_THREAT` (`130`, `SpellEffects.cpp:4919-4930`)
//! - `SPELL_EFFECT_ACTIVATE_RUNE` (`146`, `SpellEffects.cpp:4827-4865`)
//! - `SPELL_EFFECT_QUEST_START` (`150`, `SpellEffects.cpp:4800-4825`)
//! - `SPELL_EFFECT_CREATE_TAMED_PET` (`153`, `SpellEffects.cpp:4867-4896`)

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{LazyLock, Mutex};

use tracing::debug;
use wow_constants::unit::PowerType;
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::spell::spell_effect_types as effect_types;
use wow_entities::{
    GameObject, GoState, LootState, MapObjectRecord, Pet, PetType, PlayerQuestStatusRecord,
};
use wow_packet::packets::spell::SpellTargetData;
use wow_world_core::session::connection_identity::unix_now;

use super::SpellExecutionHostLikeCpp;
use super::guardian_stats::{
    OwnerGuardianStatSnapshotLikeCpp, init_pet_stats_and_spells_for_level_like_cpp,
};
use super::pet_lifecycle_signals::{
    PendingPetLifecycleSignalLikeCpp, push_pending_pet_lifecycle_signal_like_cpp,
};

static SPELL_PET_NUMBER_COUNTER: AtomicI64 = AtomicI64::new(100_000);

fn next_spell_pet_number() -> u32 {
    SPELL_PET_NUMBER_COUNTER.fetch_add(1, Ordering::Relaxed) as u32
}

/// C++ `CLASS_HUNTER` (`SharedDefines.h`).
const CLASS_HUNTER_LIKE_CPP: u8 = 3;
/// C++ `CLASS_DEATH_KNIGHT` (`SharedDefines.h`).
const CLASS_DEATH_KNIGHT_LIKE_CPP: u8 = 6;
/// C++ `QUEST_STATUS_INCOMPLETE` (`QuestDef.h`).
const QUEST_STATUS_INCOMPLETE_LIKE_CPP: u8 = 3;
/// C++ `GO_FLAG_LOCKED` (`SharedDefines.h`).
const GO_FLAG_LOCKED_LIKE_CPP: u32 = 0x0000_0002;
/// C++ `GO_FLAG_NOT_SELECTABLE` (`SharedDefines.h`).
const GO_FLAG_NOT_SELECTABLE_LIKE_CPP: u32 = 0x0000_0010;

/// Non-colliding counter range for runtime spell-summoned / tamed pets.
static SPELL_PET_COUNTER: AtomicI64 = AtomicI64::new(0x5000_0000);

fn next_spell_pet_low_guid() -> i64 {
    SPELL_PET_COUNTER.fetch_add(1, Ordering::Relaxed)
}

/// Triggered `SPELL_EFFECT_SEND_EVENT` (`61`) record (`GameEvents::Trigger`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TriggeredSpellEventLikeCpp {
    pub event_id: u32,
    pub spell_id: i32,
    pub caster_guid: ObjectGuid,
    pub target_guid: ObjectGuid,
}

static TRIGGERED_SPELL_EVENTS: LazyLock<Mutex<Vec<TriggeredSpellEventLikeCpp>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

/// Drain recorded `SPELL_EFFECT_SEND_EVENT` triggers for world/script dispatch.
pub fn take_triggered_spell_events_like_cpp() -> Vec<TriggeredSpellEventLikeCpp> {
    TRIGGERED_SPELL_EVENTS
        .lock()
        .map(|mut events| std::mem::take(&mut *events))
        .unwrap_or_default()
}

/// C++ `Spell::EffectActivateRune` (`SpellEffects.cpp:4827-4865` & `5793-5864`):
/// executes in `SPELL_EFFECT_HANDLE_LAUNCH` before `Spell::SendSpellGo` so
/// `RemainingRunes.Count` reports the activated rune mask, and emits
/// `SMSG_ADD_RUNE_POWER` (`0x26B8`) + `SMSG_RESYNC_RUNES` (`0x2C5C`) when
/// canonical 6-slot DK runes are active.
pub(super) fn apply_activate_rune_launch_effects_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_info: &wow_data::SpellInfo,
    caster_guid: ObjectGuid,
    player_guid: ObjectGuid,
) {
    const SPELL_BLOOD_TAP_LIKE_CPP: i32 = 45_529;
    const SPELL_EMPOWER_RUNE_WEAPON_LIKE_CPP: i32 = 47_568;

    if caster_guid != player_guid {
        return;
    }
    let mut activate_requests: Vec<(i32, u8)> = Vec::new();
    let mut total_count = 0_i32;
    for effect in spell_info.effects() {
        if effect.effect == effect_types::SPELL_EFFECT_ACTIVATE_RUNE {
            let count_i32 = effect.effect_base_points.max(1);
            total_count = total_count.saturating_add(count_i32);
            activate_requests.push((
                effect.effect_misc_value_1,
                count_i32.min(i32::from(u8::MAX)) as u8,
            ));
        }
    }
    if total_count == 0 && spell_info.effect_type == effect_types::SPELL_EFFECT_ACTIVATE_RUNE {
        let count_i32 = spell_info.effect_base_points.max(1);
        total_count = count_i32;
        activate_requests.push((0, count_i32.min(i32::from(u8::MAX)) as u8));
    }
    if total_count == 0 {
        return;
    }

    let publication = host
        .core()
        .mutate_canonical_player_like_cpp(|player| {
            if player.unit().data().class_id != CLASS_DEATH_KNIGHT_LIKE_CPP {
                return None;
            }
            if player.dk_runes().is_some() {
                let mut added_runes_mask = 0_u32;
                if spell_info.spell_id == SPELL_EMPOWER_RUNE_WEAPON_LIKE_CPP {
                    if let Some(res) = player
                        .activate_dk_rune_like_cpp(None, wow_entities::MAX_RUNES_LIKE_CPP as u8)
                    {
                        added_runes_mask |= res.added_runes_mask;
                    }
                } else {
                    for &(misc_value_1, count) in &activate_requests {
                        let preferred =
                            crate::player_cast::dk_rune_costs::rune_type_from_effect_misc_like_cpp(
                                misc_value_1,
                            );
                        let mut activated = 0_usize;
                        if let Some(res) = player.activate_dk_rune_like_cpp(preferred, count) {
                            added_runes_mask |= res.added_runes_mask;
                            activated = res.activated_slots.len();
                        }
                        if activated < usize::from(count)
                            && misc_value_1 == 0
                            && spell_info.spell_id != SPELL_BLOOD_TAP_LIKE_CPP
                        {
                            let remaining = count.saturating_sub(activated as u8);
                            if let Some(res) = player.activate_dk_rune_like_cpp(None, remaining) {
                                added_runes_mask |= res.added_runes_mask;
                            }
                        }
                    }
                }
                let resync_snapshot = player.dk_runes_resync_snapshot_like_cpp();
                let values_update = player.values_update(true);
                return Some((added_runes_mask, resync_snapshot, values_update));
            }
            let max_runes = player.get_max_power(PowerType::Runes);
            let cur_runes = player.get_power(PowerType::Runes);
            if max_runes > 0 {
                let next = cur_runes.saturating_add(total_count).min(max_runes);
                player.unit_mut().set_power(PowerType::Runes, next);
            }
            None
        })
        .flatten();

    if let Some((added_runes_mask, resync_snapshot, values_update)) = publication {
        host.core()
            .send_player_values_update_like_cpp(&values_update);
        if added_runes_mask != 0 {
            let add_pkt =
                crate::player_cast::add_rune_power_packet_from_mask_like_cpp(added_runes_mask);
            host.core().send_packet(&add_pkt);
        }
        if let Some(snapshot) = resync_snapshot {
            let resync_pkt =
                crate::player_cast::resync_runes_packet_from_snapshot_like_cpp(snapshot);
            host.core().send_packet_realm(&resync_pkt);
        }
    }
}

/// Returns whether `effect` is handled by the Wave P2.28 summon/object/world dispatcher.
pub(super) const fn is_summon_or_world_effect_like_cpp(effect: u32) -> bool {
    matches!(
        effect,
        effect_types::SPELL_EFFECT_TAME_CREATURE
            | effect_types::SPELL_EFFECT_SUMMON_PET
            | effect_types::SPELL_EFFECT_SEND_EVENT
            | effect_types::SPELL_EFFECT_ACTIVATE_OBJECT
            | effect_types::SPELL_EFFECT_REDIRECT_THREAT
            | effect_types::SPELL_EFFECT_ACTIVATE_RUNE
            | effect_types::SPELL_EFFECT_QUEST_START
            | effect_types::SPELL_EFFECT_CREATE_TAMED_PET
    )
}

/// C++ `Spell::EffectTameCreature` tamed pet level rule (`SpellEffects.cpp:2561`):
/// `max(creature_level, caster_level - 5)`.
#[must_use]
pub const fn tamed_pet_level_like_cpp(creature_level: i32, caster_level: i32) -> i32 {
    let min_level = if caster_level > 5 {
        caster_level - 5
    } else {
        1
    };
    let effective = if creature_level < min_level {
        min_level
    } else {
        creature_level
    };
    if effective < 1 { 1 } else { effective }
}

/// Apply C++ `GameObject::ActivateObject` (`GameObject.cpp:2322-2380`,
/// `GameObjectData.h:1361-1386`) directly to a canonical `GameObject`.
pub(crate) fn apply_gameobject_action_like_cpp(
    go: &mut GameObject,
    action_raw: u32,
    caster_guid: ObjectGuid,
) -> bool {
    match action_raw {
        // AnimateCustom0..=3 (`1..=4`)
        1..=4 => {
            go.set_go_anim_progress_like_cpp((action_raw * 60).min(255) as u8);
            true
        }
        // Disturb (`5`) / Open (`8`)
        5 | 8 => {
            go.set_go_state(GoState::Active);
            go.set_loot_state(LootState::Activated, Some(caster_guid));
            true
        }
        // Unlock (`6`)
        6 => {
            let flags = go.data().flags & !GO_FLAG_LOCKED_LIKE_CPP;
            go.set_flags(flags);
            true
        }
        // Lock (`7`)
        7 => {
            let flags = go.data().flags | GO_FLAG_LOCKED_LIKE_CPP;
            go.set_flags(flags);
            true
        }
        // OpenAndUnlock (`9`)
        9 => {
            let flags = go.data().flags & !GO_FLAG_LOCKED_LIKE_CPP;
            go.set_flags(flags);
            go.set_go_state(GoState::Active);
            go.set_loot_state(LootState::Activated, Some(caster_guid));
            true
        }
        // Close (`10`)
        10 => {
            go.set_go_state(GoState::Ready);
            go.set_loot_state(LootState::JustDeactivated, None);
            true
        }
        // ToggleOpen (`11`)
        11 => {
            if go.data().state == GoState::Active as i8 {
                go.set_go_state(GoState::Ready);
                go.set_loot_state(LootState::JustDeactivated, None);
            } else {
                go.set_go_state(GoState::Active);
                go.set_loot_state(LootState::Activated, Some(caster_guid));
            }
            true
        }
        // Destroy (`12`)
        12 => {
            go.set_go_state(GoState::Destroyed);
            true
        }
        // Rebuild (`13`)
        13 => {
            go.set_go_state(GoState::Ready);
            true
        }
        // Despawn (`15`)
        15 => {
            go.set_loot_state(LootState::JustDeactivated, None);
            go.set_respawn_time(unix_now());
            true
        }
        // MakeInert (`16`)
        16 => {
            let flags = go.data().flags | GO_FLAG_NOT_SELECTABLE_LIKE_CPP;
            go.set_flags(flags);
            true
        }
        // MakeActive (`17`)
        17 => {
            let flags = go.data().flags & !GO_FLAG_NOT_SELECTABLE_LIKE_CPP;
            go.set_flags(flags);
            true
        }
        // CloseAndLock (`18`)
        18 => {
            let flags = go.data().flags | GO_FLAG_LOCKED_LIKE_CPP;
            go.set_flags(flags);
            go.set_go_state(GoState::Ready);
            go.set_loot_state(LootState::JustDeactivated, None);
            true
        }
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_pet_on_active_map_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    owner_guid: ObjectGuid,
    entry: u32,
    pet_type: PetType,
    level: i32,
    spawn_pos: Position,
    despawn_creature_guid: Option<ObjectGuid>,
    created_by_spell: u32,
) -> Option<ObjectGuid> {
    let pet_level = level.clamp(1, i32::from(u8::MAX)) as u8;
    let owner_snapshot = host
        .core()
        .canonical_player_snapshot_like_cpp(OwnerGuardianStatSnapshotLikeCpp::from_player)
        .unwrap_or_default();
    let xp_for_pet_level = host
        .hub_ref()
        .resolved_player_xp_for_level_like_cpp(pet_level)
        .unwrap_or_else(|| u32::from(pet_level).saturating_mul(400));
    let pet_number = next_spell_pet_number();
    let (template, base_stats, family_spells, default_spells, levelup_spells) = {
        let cats = &host.hub_ref().catalogs;
        #[cfg(any(test, feature = "test-fixtures"))]
        let base_stats = cats.creature_base_stats_store_like_cpp.clone();
        #[cfg(not(any(test, feature = "test-fixtures")))]
        let base_stats: Option<std::sync::Arc<wow_data::CreatureBaseStatsStoreLikeCpp>> = None;
        (
            cats.creature_template_lifecycle_store_like_cpp()
                .and_then(|s| s.get(entry))
                .cloned(),
            base_stats,
            cats.spell_catalogs.pet_family_spell_store.clone(),
            cats.spell_catalogs.pet_default_spell_store.clone(),
            cats.spell_catalogs.pet_levelup_spell_store.clone(),
        )
    };

    let pet_guid = {
        let core = host.core();
        let handle = core.player_handle_like_cpp?;
        let manager_lock = core.canonical_map_manager.as_ref()?;
        let mut manager = manager_lock.lock().ok()?;
        let wow_map::PlayerResidenceLikeCpp::Active(key) =
            manager.player_residence_like_cpp(handle)?
        else {
            return None;
        };
        let map_entry = manager.find_map_mut(key.map_id, key.instance_id)?;
        if let Some(wild_guid) = despawn_creature_guid {
            let _ = map_entry
                .map_mut()
                .with_creature_mut_like_cpp(wild_guid, |c| {
                    c.unit_mut().set_health(0);
                    c.combat_stop();
                    let _ = c.forced_despawn_runtime(0, 0, unix_now());
                });
        }
        let low_guid = next_spell_pet_low_guid();
        let pet_guid = ObjectGuid::create_world_object(
            HighGuid::Pet,
            0,
            owner_guid.realm_id(),
            key.map_id as u16,
            0,
            entry,
            low_guid,
        );
        let mut pet = Pet::new(owner_guid, pet_type);
        pet.creature_mut()
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(pet_guid);
        pet.creature_mut()
            .unit_mut()
            .world_mut()
            .object_mut()
            .set_entry(entry);
        if let Some(ref tpl) = template
            && !tpl.name.is_empty()
        {
            pet.creature_mut()
                .unit_mut()
                .world_mut()
                .set_name(&tpl.name);
        }
        pet.creature_mut()
            .unit_mut()
            .world_mut()
            .set_map(key.map_id, key.instance_id)
            .ok()?;
        pet.creature_mut()
            .unit_mut()
            .world_mut()
            .relocate(spawn_pos);
        pet.set_created_by_spell_id_like_cpp(created_by_spell);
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
        if let Some(ci) = pet
            .creature_mut()
            .unit_mut()
            .subsystems_mut()
            .control
            .charm_info
            .as_mut()
        {
            ci.pet_number = pet_number;
        }
        let _ = pet.add_to_world_like_cpp();
        let record = MapObjectRecord::new_pet(pet).ok()?;
        map_entry
            .map_mut()
            .add_map_object_record_to_map_like_cpp(record)
            .ok()?;
        pet_guid
    };
    host.hub_mut()
        .attach_resummoned_player_pet_like_cpp(pet_guid);
    push_pending_pet_lifecycle_signal_like_cpp(
        owner_guid,
        PendingPetLifecycleSignalLikeCpp::PersistAndInitializePet {
            pet_guid,
            pet_number,
            entry,
            pet_type: pet_type as u8,
            created_by_spell,
            slot: 0,
            level: pet_level,
        },
    );
    Some(pet_guid)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn dispatch_summon_or_world_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_id: i32,
    effect: u32,
    base_points: i32,
    misc_value_1: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
    direct_target_data: &SpellTargetData,
    fallback_target_data: &SpellTargetData,
) {
    match effect {
        effect_types::SPELL_EFFECT_TAME_CREATURE => {
            if caster_guid != player_guid || !target_guid.is_creature() {
                return;
            }
            if host.hub_ref().represented_pet_guid_like_cpp().is_some() {
                return;
            }
            let Some((caster_class, caster_level, caster_pos)) =
                host.core().canonical_player_snapshot_like_cpp(|p| {
                    (
                        p.unit().data().class_id,
                        p.unit().data().level,
                        p.unit().world().position(),
                    )
                })
            else {
                return;
            };
            if caster_class != CLASS_HUNTER_LIKE_CPP {
                return;
            }
            let Some((creature_entry, creature_level)) = host
                .core()
                .with_represented_creature_like_cpp(target_guid, |c| {
                    (c.entry(), c.unit().data().level)
                })
            else {
                return;
            };
            let level = tamed_pet_level_like_cpp(creature_level, caster_level);
            let _ = spawn_pet_on_active_map_like_cpp(
                host,
                player_guid,
                creature_entry,
                PetType::Hunter,
                level,
                caster_pos,
                Some(target_guid),
                spell_id.max(0) as u32,
            );
        }
        effect_types::SPELL_EFFECT_CREATE_TAMED_PET => {
            if target_guid != player_guid || misc_value_1 <= 0 {
                return;
            }
            if host.hub_ref().represented_pet_guid_like_cpp().is_some() {
                return;
            }
            let Some((caster_class, caster_level, caster_pos)) =
                host.core().canonical_player_snapshot_like_cpp(|p| {
                    (
                        p.unit().data().class_id,
                        p.unit().data().level,
                        p.unit().world().position(),
                    )
                })
            else {
                return;
            };
            if caster_class != CLASS_HUNTER_LIKE_CPP {
                return;
            }
            let _ = spawn_pet_on_active_map_like_cpp(
                host,
                player_guid,
                misc_value_1 as u32,
                PetType::Hunter,
                caster_level,
                caster_pos,
                None,
                spell_id.max(0) as u32,
            );
        }
        effect_types::SPELL_EFFECT_SUMMON_PET => {
            if caster_guid != player_guid {
                return;
            }
            let Some((caster_level, caster_pos)) =
                host.core().canonical_player_snapshot_like_cpp(|p| {
                    (p.unit().data().level, p.unit().world().position())
                })
            else {
                return;
            };
            let pet_entry = misc_value_1.max(0) as u32;
            if let Some(existing_pet_guid) = host.hub_ref().represented_pet_guid_like_cpp() {
                // C++ SpellEffects.cpp:2608-2629: relocate existing pet of matching type.
                let same_or_any = {
                    let core = host.core();
                    core.player_handle_like_cpp
                        .and_then(|handle| {
                            let mgr = core.canonical_map_manager.as_ref()?.lock().ok()?;
                            let wow_map::PlayerResidenceLikeCpp::Active(key) =
                                mgr.player_residence_like_cpp(handle)?
                            else {
                                return None;
                            };
                            let map = mgr.find_map(key.map_id, key.instance_id)?.map();
                            let pet = map.get_typed_pet(existing_pet_guid)?;
                            Some((
                                pet.creature().is_alive(),
                                pet_entry == 0 || pet.creature().entry() == pet_entry,
                            ))
                        })
                        .unwrap_or((false, false))
                };
                if same_or_any.1 {
                    if same_or_any.0
                        && let Some(handle) = host.core().player_handle_like_cpp
                        && let Some(lock) = host.core().canonical_map_manager.as_ref()
                        && let Ok(mut mgr) = lock.lock()
                        && let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
                            mgr.player_residence_like_cpp(handle)
                        && let Some(map_entry) = mgr.find_map_mut(key.map_id, key.instance_id)
                    {
                        let _ = map_entry
                            .map_mut()
                            .relocate_map_object_like_cpp(existing_pet_guid, caster_pos);
                    }
                    return;
                }
            }
            if pet_entry > 0 {
                let _ = spawn_pet_on_active_map_like_cpp(
                    host,
                    player_guid,
                    pet_entry,
                    PetType::Summon,
                    caster_level,
                    caster_pos,
                    None,
                    spell_id.max(0) as u32,
                );
            } else {
                // C++ `SpellEffects.cpp:2640-2647` / `Player::SummonPet`: Hunter `Call Pet`
                // (`entry == 0`, spell `883`) loads active pet from `PetStable` / `character_pet`.
                let slot = u8::try_from(base_points).ok();
                push_pending_pet_lifecycle_signal_like_cpp(
                    player_guid,
                    PendingPetLifecycleSignalLikeCpp::CallHunterPet {
                        slot,
                        spawn_pos: caster_pos,
                    },
                );
            }
        }
        effect_types::SPELL_EFFECT_ACTIVATE_OBJECT => {
            let go_guid = if target_guid.is_game_object() {
                target_guid
            } else if direct_target_data.unit.is_game_object() {
                direct_target_data.unit
            } else if fallback_target_data.unit.is_game_object() {
                fallback_target_data.unit
            } else {
                return;
            };
            let action_raw = misc_value_1.max(0) as u32;
            let core = host.core();
            if let Some(handle) = core.player_handle_like_cpp
                && let Some(lock) = core.canonical_map_manager.as_ref()
                && let Ok(mut mgr) = lock.lock()
                && let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
                    mgr.player_residence_like_cpp(handle)
                && let Some(map_entry) = mgr.find_map_mut(key.map_id, key.instance_id)
                && let Some(go) = map_entry.map_mut().get_typed_game_object_mut(go_guid)
            {
                let applied = apply_gameobject_action_like_cpp(go, action_raw, caster_guid);
                debug!(
                    account = core.account_id,
                    go = %go_guid,
                    action = action_raw,
                    applied,
                    "EffectActivateObject processed"
                );
            }
        }
        effect_types::SPELL_EFFECT_QUEST_START => {
            if target_guid != player_guid || misc_value_1 <= 0 {
                return;
            }
            let quest_id = misc_value_1 as u32;
            let now = unix_now();
            let _ = host.core().mutate_canonical_player_like_cpp(|player| {
                let quests = &mut player.gameplay_state_mut().quests;
                if quests.status_like_cpp(quest_id).is_none()
                    && !quests.rewarded_quest_ids_like_cpp().contains(&quest_id)
                {
                    quests.add_active_status_like_cpp(
                        quest_id,
                        PlayerQuestStatusRecord {
                            quest_id,
                            status: QUEST_STATUS_INCOMPLETE_LIKE_CPP,
                            explored: false,
                            accept_time_secs: now,
                            end_time_secs: 0,
                            objective_counts: Vec::new(),
                            slot: 25,
                        },
                    );
                }
            });
        }
        effect_types::SPELL_EFFECT_REDIRECT_THREAT => {
            if target_guid.is_empty() {
                return;
            }
            let pct = base_points.max(0) as u32;
            if let Some(map_key) = host.core().current_canonical_player_map_key_like_cpp()
                && let Some(manager) = host.core().canonical_map_manager.as_ref().cloned()
                && let Ok(mut guard) = manager.lock()
                && let Some(managed) = guard.find_map_mut(map_key.map_id, map_key.instance_id)
            {
                let _ = wow_world_entities::register_redirect_threat_on_map_like_cpp(
                    managed.map_mut(),
                    caster_guid,
                    spell_id,
                    target_guid,
                    pct,
                );
            }
        }
        effect_types::SPELL_EFFECT_ACTIVATE_RUNE => {
            // Executed in pre-Go `apply_activate_rune_launch_effects_like_cpp`
            // matching C++ `SPELL_EFFECT_HANDLE_LAUNCH` (`SpellEffects.cpp:4829`).
        }
        effect_types::SPELL_EFFECT_SEND_EVENT => {
            if misc_value_1 <= 0 {
                return;
            }
            if let Ok(mut events) = TRIGGERED_SPELL_EVENTS.lock() {
                events.push(TriggeredSpellEventLikeCpp {
                    event_id: misc_value_1 as u32,
                    spell_id,
                    caster_guid,
                    target_guid,
                });
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tamed_pet_level_and_gameobject_actions_match_cpp_343() {
        assert_eq!(tamed_pet_level_like_cpp(12, 20), 15);
        assert_eq!(tamed_pet_level_like_cpp(19, 20), 19);
        assert_eq!(tamed_pet_level_like_cpp(1, 3), 1);

        let caster = ObjectGuid::create_player(1, 42);
        let mut go = GameObject::new();
        go.set_go_state(GoState::Ready);
        go.set_flags(GO_FLAG_LOCKED_LIKE_CPP);

        // OpenAndUnlock (9): clears GO_FLAG_LOCKED and sets GO_STATE_ACTIVE.
        assert!(apply_gameobject_action_like_cpp(&mut go, 9, caster));
        assert_eq!(go.data().flags & GO_FLAG_LOCKED_LIKE_CPP, 0);
        assert_eq!(go.data().state, GoState::Active as i8);
        assert_eq!(go.loot_state(), LootState::Activated);

        // ToggleOpen (11): flips Active -> Ready.
        assert!(apply_gameobject_action_like_cpp(&mut go, 11, caster));
        assert_eq!(go.data().state, GoState::Ready as i8);
        assert_eq!(go.loot_state(), LootState::JustDeactivated);

        // CloseAndLock (18): locks and keeps Ready.
        assert!(apply_gameobject_action_like_cpp(&mut go, 18, caster));
        assert_ne!(go.data().flags & GO_FLAG_LOCKED_LIKE_CPP, 0);

        // Destroy (12) then Rebuild (13).
        assert!(apply_gameobject_action_like_cpp(&mut go, 12, caster));
        assert_eq!(go.data().state, GoState::Destroyed as i8);
        assert!(apply_gameobject_action_like_cpp(&mut go, 13, caster));
        assert_eq!(go.data().state, GoState::Ready as i8);

        // MakeInert (16) then MakeActive (17).
        assert!(apply_gameobject_action_like_cpp(&mut go, 16, caster));
        assert_ne!(go.data().flags & GO_FLAG_NOT_SELECTABLE_LIKE_CPP, 0);
        assert!(apply_gameobject_action_like_cpp(&mut go, 17, caster));
        assert_eq!(go.data().flags & GO_FLAG_NOT_SELECTABLE_LIKE_CPP, 0);
    }

    #[test]
    fn redirect_threat_canonical_combat_subsystem_tracks_caps_and_clears_bindings() {
        let tank = ObjectGuid::create_player(1, 202);
        let offtank = ObjectGuid::create_player(1, 203);
        let mut combat = wow_entities::CombatSubsystem::default();
        combat.register_redirect_threat_like_cpp(34477, tank, 70);
        combat.register_redirect_threat_like_cpp(57934, offtank, 60);
        assert_eq!(
            combat.lookup_redirect_threat_like_cpp(34477),
            Some((tank, 70))
        );
        assert_eq!(
            combat.redirect_info_like_cpp(),
            &[(tank, 70), (offtank, 30)]
        );
        combat.unregister_redirect_threat_like_cpp(34477);
        assert_eq!(combat.lookup_redirect_threat_like_cpp(34477), None);
        assert_eq!(combat.redirect_info_like_cpp(), &[(offtank, 60)]);
    }
}
