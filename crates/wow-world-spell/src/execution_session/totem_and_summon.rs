// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ 3.4.3 Live Shaman Totems, `SummonProperties.db2` Summon Dispatch
//! (`Spell::EffectSummonType`, `SpellEffects.cpp:1807-1960`), `Totem::InitStats` /
//! `Totem::InitSummon` / `Totem::IsImmunedToSpellEffect` (`Totem.cpp:29-168`), and
//! `Spell::EffectDestroyAllTotems` Totemic Recall mana refund (`SpellEffects.cpp:4271-4306`,
//! Wave P2.192 / `#48`).

use std::sync::atomic::{AtomicI64, Ordering};

use tracing::debug;
use wow_constants::object::TempSummonType;
use wow_constants::unit::PowerType;
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::spell::{aura_types, spell_effect_types};
use wow_entities::{
    Creature, CreatureTotemRuntimeLikeCpp, MAX_CREATURE_SPELLS, MAX_UNIT_TOTEM_SLOT,
    MapObjectRecord, OwnedUnitAreaAuraEffectLikeCpp, OwnedUnitAreaAuraLikeCpp,
    SUMMON_SLOT_ANY_TOTEM, TotemType, UNIT_MASK_MINION, UNIT_MASK_SUMMON, UNIT_MASK_TOTEM,
    UNIT_SUMMON_SLOT_TOTEM, UPDATE_TARGET_MAP_INTERVAL_MS_LIKE_CPP,
};
use wow_packet::packets::combat::SpellEnergizeLog;
use wow_packet::packets::spell::SpellTargetData;
use wow_packet::packets::totem::TotemCreated;
use wow_world_core::entity_update_bridge::unit_values_update_to_update_object;
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;

use super::SpellExecutionHostLikeCpp;
use super::totem_summon_helpers::{
    apply_initial_totem_area_aura_targets_like_cpp, spawn_non_totem_summons_like_cpp,
};

/// C++ `SummonTitle` (`SharedDefines.h:6054-6076`).
pub const SUMMON_TITLE_NONE_LIKE_CPP: i32 = 0;
pub const SUMMON_TITLE_PET_LIKE_CPP: i32 = 1;
pub const SUMMON_TITLE_GUARDIAN_LIKE_CPP: i32 = 2;
pub const SUMMON_TITLE_MINION_LIKE_CPP: i32 = 3;
pub const SUMMON_TITLE_TOTEM_LIKE_CPP: i32 = 4;
pub const SUMMON_TITLE_COMPANION_LIKE_CPP: i32 = 5;
pub const SUMMON_TITLE_RUNEBLADE_LIKE_CPP: i32 = 6;
pub const SUMMON_TITLE_VEHICLE_LIKE_CPP: i32 = 9;
pub const SUMMON_TITLE_MOUNT_LIKE_CPP: i32 = 10;
pub const SUMMON_TITLE_LIGHTWELL_LIKE_CPP: i32 = 11;

/// C++ `SummonCategory` (`SharedDefines.h:6040-6052`).
pub const SUMMON_CATEGORY_WILD_LIKE_CPP: i32 = 0;
pub const SUMMON_CATEGORY_ALLY_LIKE_CPP: i32 = 1;
pub const SUMMON_CATEGORY_PET_LIKE_CPP: i32 = 2;
pub const SUMMON_CATEGORY_PUPPET_LIKE_CPP: i32 = 3;
pub const SUMMON_CATEGORY_VEHICLE_LIKE_CPP: i32 = 4;
pub const SUMMON_CATEGORY_UNK_LIKE_CPP: i32 = 5;

/// C++ `Spell::EffectDestroyAllTotems` Totemic Recall mana refund spell (`SpellEffects.cpp:4310`).
pub const SPELL_TOTEMIC_RECALL_ENERGIZE_LIKE_CPP: i32 = 39_104;

/// C++ `SummonPropertiesFlags::JoinSummonerSpawnGroup` (`DBCEnums.h`).
const SUMMON_PROP_FLAG_JOIN_SPAWN_GROUP_LIKE_CPP: i32 = 0x0000_0040;

/// Default totem duration when `SpellDuration.db2` is absent/0 in lightweight unit tests (120 s).
const DEFAULT_TOTEM_DURATION_MS_LIKE_CPP: i32 = 120_000;

/// Default active-totem spell range in cm (20.0 yd, e.g. Searing Totem) when `SpellRange.db2` is absent.
const DEFAULT_ACTIVE_TOTEM_RANGE_CM_LIKE_CPP: u32 = 2_000;

/// Non-colliding runtime counter for `SPELL_EFFECT_SUMMON` creatures & totems.
pub(super) static NEXT_SUMMON_TYPE_GUID_COUNTER: AtomicI64 = AtomicI64::new(0x5800_0000);

/// C++ `Spell::EffectSummonType` multi-summon `MiscValueB` (`SummonProperties.ID`) allowlist
/// (`SpellEffects.cpp:1855-1877` — Mirror Image, Force of Nature, Army of the Dead, etc.).
#[must_use]
pub const fn is_multi_summon_properties_id_like_cpp(misc_value_b: i32) -> bool {
    matches!(
        misc_value_b,
        64 | 61
            | 1101
            | 66
            | 648
            | 2301
            | 1061
            | 1261
            | 629
            | 181
            | 715
            | 1562
            | 833
            | 1161
            | 713
    )
}

/// C++ `Totem::IsImmunedToSpellEffect` (`Totem.cpp:145-168`):
/// totems are immune to all positive non-dummy/non-script spells unless `TargetA` is
/// `TARGET_UNIT_CASTER` (`1`) or an explicit `TARGET_CHECK_ENTRY` target, and are always immune
/// to `SPELL_AURA_PERIODIC_DAMAGE` (`3`), `SPELL_AURA_PERIODIC_LEECH` (`53`),
/// `SPELL_AURA_MOD_FEAR` (`7`), and `SPELL_AURA_TRANSFORM` (`56`).
#[must_use]
pub fn totem_is_immuned_to_spell_effect_like_cpp(
    spell_info: &wow_data::SpellInfo,
    effect: &wow_data::SpellEffectInfo,
) -> bool {
    let is_target_check_entry = matches!(effect.implicit_target_1, 7 | 8 | 38 | 58 | 129);
    if effect.effect != spell_effect_types::SPELL_EFFECT_DUMMY
        && effect.effect != spell_effect_types::SPELL_EFFECT_SCRIPT_EFFECT
        && wow_data::represented_spell_is_positive_like_cpp(spell_info)
        && effect.implicit_target_1 != 1 // TARGET_UNIT_CASTER
        && !is_target_check_entry
    {
        return true;
    }

    matches!(
        effect.effect_aura,
        aura_types::SPELL_AURA_PERIODIC_DAMAGE
            | aura_types::SPELL_AURA_PERIODIC_LEECH
            | aura_types::SPELL_AURA_MOD_FEAR
            | aura_types::SPELL_AURA_TRANSFORM
    )
}

/// Check whether `target_guid` is a live totem creature on the active player's map that is
/// immune to ALL `APPLY_AURA` effects (or a given single effect) of `spell_info`
/// (`Totem::IsImmunedToSpellEffect`, `Totem.cpp:145-168`).
#[must_use]
pub(crate) fn is_creature_totem_immuned_to_spell_auras_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    target_guid: ObjectGuid,
    spell_info: &wow_data::SpellInfo,
    effect_mask: u32,
) -> bool {
    if !target_guid.is_creature() {
        return false;
    }
    let is_totem = host
        .core()
        .with_represented_creature_like_cpp(target_guid, |c| c.is_totem_unit_type_like_cpp())
        .unwrap_or(false);
    if !is_totem {
        return false;
    }
    let matching_effects: Vec<_> = spell_info
        .effects()
        .iter()
        .filter(|e| e.effect_index < 32 && (effect_mask & (1u32 << e.effect_index)) != 0)
        .collect();
    !matching_effects.is_empty()
        && matching_effects
            .iter()
            .all(|e| totem_is_immuned_to_spell_effect_like_cpp(spell_info, e))
}

/// Check whether `target_guid` is a live totem creature immune to a direct effect (e.g. Heal).
#[must_use]
pub(crate) fn is_creature_totem_immuned_to_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    target_guid: ObjectGuid,
    spell_info: &wow_data::SpellInfo,
    effect_index: u32,
) -> bool {
    if !target_guid.is_creature() {
        return false;
    }
    let is_totem = host
        .core()
        .with_represented_creature_like_cpp(target_guid, |c| c.is_totem_unit_type_like_cpp())
        .unwrap_or(false);
    if !is_totem {
        return false;
    }
    spell_info
        .effects()
        .iter()
        .find(|e| e.effect_index == effect_index)
        .is_some_and(|e| totem_is_immuned_to_spell_effect_like_cpp(spell_info, e))
}

/// C++ `Spell::EffectSummonType` (`SPELL_EFFECT_SUMMON = 28`, `SpellEffects.cpp:1807-1960`)
/// + `Totem::InitStats` / `Totem::InitSummon` (`Totem.cpp:53-98`).
#[allow(clippy::too_many_arguments)]
pub(in crate::execution_session) async fn apply_summon_type_effect_like_cpp<
    H: SpellExecutionHostLikeCpp,
>(
    host: &mut H,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    spell_id: i32,
    spell_difficulty_id: u8,
    creature_entry: u32,
    summon_properties_id: i32,
    damage: i32,
    cast_id: ObjectGuid,
    caster_guid: ObjectGuid,
    effect_target_data: &SpellTargetData,
    fallback_target_data: &SpellTargetData,
) -> Vec<ObjectGuid> {
    if creature_entry == 0 {
        return Vec::new();
    }

    let num_summons: u32 = if is_multi_summon_properties_id_like_cpp(summon_properties_id) {
        if damage > 0 { damage as u32 } else { 1 }
    } else {
        1
    };

    // Snapshot catalogs before touching MapManager.
    let (
        summon_props,
        db2_duration_ms,
        template_snapshot,
        racial_totem_display_id,
        spell_store,
        diff_store,
        radius_store,
        range_store,
    ) = {
        let hub = host.hub_ref();
        let props = u32::try_from(summon_properties_id)
            .ok()
            .filter(|&id| id > 0)
            .and_then(|id| {
                hub.catalogs
                    .spell_catalogs
                    .summon_properties_store()
                    .and_then(|s| s.get(id).cloned())
            });
        let diffs = hub.catalogs.difficulty_store().cloned();
        let spells = hub.catalogs.spell_store().cloned();
        let dur_idx = spells
            .as_deref()
            .and_then(|s| {
                s.duration_index_for_difficulty_like_cpp(
                    spell_id,
                    spell_difficulty_id,
                    diffs.as_deref(),
                )
            })
            .unwrap_or(0);
        let db2_ms = if dur_idx != 0 {
            wow_data::spell_duration_ms_like_cpp(
                u32::from(dur_idx),
                hub.catalogs.spell_catalogs.spell_duration_store.as_deref(),
            )
        } else {
            0
        };
        let template = hub
            .catalogs
            .creature_template_lifecycle_store_like_cpp()
            .and_then(|s| s.get(creature_entry).cloned());
        let owner_race = host
            .core()
            .canonical_player_snapshot_like_cpp(|p| p.unit().data().race)
            .unwrap_or(0);
        let racial_model = u32::try_from(spell_id)
            .ok()
            .and_then(|sid| {
                hub.catalogs
                    .spell_catalogs
                    .spell_totem_model_store
                    .as_ref()
                    .map(|s| s.get_model_for_totem_like_cpp(sid, owner_race))
            })
            .unwrap_or(0);
        (
            props,
            db2_ms,
            template,
            racial_model,
            spells,
            diffs,
            hub.catalogs.spell_catalogs.spell_radius_store.clone(),
            hub.catalogs.spell_catalogs.spell_range_store.clone(),
        )
    };

    let is_totem = summon_props.as_ref().is_some_and(|p| {
        matches!(
            p.control,
            SUMMON_CATEGORY_WILD_LIKE_CPP
                | SUMMON_CATEGORY_ALLY_LIKE_CPP
                | SUMMON_CATEGORY_UNK_LIKE_CPP
        ) && (p.flags[0] & SUMMON_PROP_FLAG_JOIN_SPAWN_GROUP_LIKE_CPP) == 0
            && matches!(p.title, SUMMON_TITLE_TOTEM_LIKE_CPP | SUMMON_TITLE_LIGHTWELL_LIKE_CPP)
    });

    if is_totem {
        let Some(props) = summon_props else {
            return Vec::new();
        };
        if let Some(guid) = spawn_totem_like_cpp(
            host,
            creature_spawn_catalogs,
            spell_id,
            spell_difficulty_id,
            creature_entry,
            &props,
            db2_duration_ms,
            damage,
            cast_id,
            caster_guid,
            effect_target_data,
            fallback_target_data,
            template_snapshot.as_ref(),
            racial_totem_display_id,
            spell_store.as_deref(),
            diff_store.as_deref(),
            radius_store.as_deref(),
            range_store.as_deref(),
        )
        .await
        {
            return vec![guid];
        }
        return Vec::new();
    }

    spawn_non_totem_summons_like_cpp(
        host,
        creature_spawn_catalogs,
        spell_id,
        creature_entry,
        summon_props.as_ref(),
        num_summons,
        db2_duration_ms,
        caster_guid,
        effect_target_data,
        fallback_target_data,
        template_snapshot.as_ref(),
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn spawn_totem_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    spell_id: i32,
    spell_difficulty_id: u8,
    creature_entry: u32,
    props: &wow_data::SummonPropertiesEntry,
    db2_duration_ms: i32,
    damage: i32,
    cast_id: ObjectGuid,
    caster_guid: ObjectGuid,
    effect_target_data: &SpellTargetData,
    fallback_target_data: &SpellTargetData,
    template: Option<&wow_data::CreatureTemplateLifecycleRecordLikeCpp>,
    racial_totem_display_id: u32,
    spell_store: Option<&wow_data::SpellStore>,
    diff_store: Option<&wow_data::DifficultyStore>,
    radius_store: Option<&wow_data::SpellRadiusStore>,
    range_store: Option<&wow_data::SpellRangeStore>,
) -> Option<ObjectGuid> {
    let player_guid = host.player_guid().unwrap_or(ObjectGuid::EMPTY);
    let realm_id = host.core().realm_id as u16;
    let duration_ms = if db2_duration_ms > 0 {
        db2_duration_ms
    } else {
        DEFAULT_TOTEM_DURATION_MS_LIKE_CPP
    };

    // 1. Resolve map key, caster state, spawn position, and usable totem slot (`Totem.cpp:58-60`).
    let (map_id, instance_id, caster_level, caster_faction, caster_phase, spawn_pos, slot_index, existing_in_slot) =
        {
            let core = host.core();
            let handle = core.player_handle_like_cpp?;
            let manager = core.canonical_map_manager.as_ref()?.lock().ok()?;
            let wow_map::PlayerResidenceLikeCpp::Active(key) =
                manager.player_residence_like_cpp(handle)?
            else {
                return None;
            };
            let map = manager.find_map(key.map_id, key.instance_id)?.map();
            let unit = if caster_guid.is_player() {
                map.get_typed_player(caster_guid).map(|p| p.unit())
            } else if caster_guid.is_creature_or_vehicle() {
                map.get_typed_creature(caster_guid).map(|c| c.unit())
            } else {
                None
            }?;
            let caster_pos = unit.world().position();
            let spawn_pos = effect_target_data
                .dst_location
                .as_ref()
                .or(fallback_target_data.dst_location.as_ref())
                .map(|l| l.position)
                .unwrap_or_else(|| {
                    Position::new(
                        caster_pos.x + caster_pos.orientation.cos() * 2.0,
                        caster_pos.y + caster_pos.orientation.sin() * 2.0,
                        caster_pos.z,
                        caster_pos.orientation,
                    )
                });
            let slot_index = resolve_totem_slot_like_cpp(map, unit, props.slot);
            let existing = if (UNIT_SUMMON_SLOT_TOTEM..MAX_UNIT_TOTEM_SLOT).contains(&slot_index) {
                let g = unit.subsystems().control.summon_slots[slot_index];
                (!g.is_empty()).then_some(g)
            } else {
                None
            };
            (
                key.map_id,
                key.instance_id,
                unit.data().level.max(1) as u8,
                unit.data().faction_template.max(0) as u32,
                unit.world().phase_shift().clone(),
                spawn_pos,
                slot_index,
                existing,
            )
        };

    // 2. Allocate GUID and send `SMSG_TOTEM_CREATED` BEFORE removing old totem and BEFORE adding
    //    to world (`Totem.cpp:55-70`: "client requires SMSG_TOTEM_CREATED to be sent before
    //    adding to world and before removing old totem").
    let counter = NEXT_SUMMON_TYPE_GUID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let totem_guid = ObjectGuid::create_world_object(
        HighGuid::Creature,
        0,
        realm_id,
        map_id as u16,
        instance_id,
        creature_entry,
        counter,
    );

    if caster_guid == player_guid
        && (UNIT_SUMMON_SLOT_TOTEM..MAX_UNIT_TOTEM_SLOT).contains(&slot_index)
    {
        let client_slot = (slot_index - UNIT_SUMMON_SLOT_TOTEM) as u8;
        host.send_packet(&TotemCreated {
            slot: client_slot,
            totem: totem_guid,
            duration_ms,
            spell_id,
            time_mod: 1.0,
            cannot_dismiss: false,
        });
    }

    // 3. Remove any previous totem occupying the same slot (tearing down its area auras too).
    if let Some(old_guid) = existing_in_slot
        && caster_guid == player_guid
        && (UNIT_SUMMON_SLOT_TOTEM..MAX_UNIT_TOTEM_SLOT).contains(&slot_index)
    {
        let client_slot = (slot_index - UNIT_SUMMON_SLOT_TOTEM) as u8;
        let _ = host
            .hub_mut()
            .destroy_represented_totem_returning_created_spell_like_cpp(client_slot, old_guid);
    }

    // 4. Construct canonical Totem creature (`Totem::InitStats`, `Totem.cpp:72-88`).
    let mut creature = Creature::new(false);
    creature.unit_mut().world_mut().object_mut().create(totem_guid);
    creature
        .unit_mut()
        .world_mut()
        .object_mut()
        .set_entry(creature_entry);
    let _ = creature.unit_mut().world_mut().set_map(map_id, instance_id);
    creature.unit_mut().world_mut().relocate(spawn_pos);
    *creature.unit_mut().world_mut().phase_shift_mut() = caster_phase;
    creature.unit_mut().set_level(caster_level);
    creature.unit_mut().set_summoned_by_like_cpp(caster_guid);
    creature.unit_mut().set_created_by_like_cpp(caster_guid);
    creature.unit_mut().set_created_by_spell_like_cpp(spell_id);
    creature.unit_mut().subsystems_mut().control.set_owner_guid(Some(caster_guid));
    creature.add_unit_type_mask_like_cpp(UNIT_MASK_SUMMON | UNIT_MASK_MINION | UNIT_MASK_TOTEM);
    creature.set_summon_like_cpp(true);
    creature.init_temp_summon_like_cpp(TempSummonType::ManualDespawn, duration_ms as u32, caster_guid);

    let mut template_spells = [0u32; MAX_CREATURE_SPELLS];
    let mut display_id = creature_entry;
    if let Some(tpl) = template {
        for (idx, &sp) in tpl.spells.iter().enumerate().take(MAX_CREATURE_SPELLS) {
            creature.set_spell(idx, sp);
            template_spells[idx] = sp;
        }
        if let Some(model) = tpl.models.first()
            && model.creature_display_id != 0
        {
            display_id = model.creature_display_id;
        }
    }
    // Racial totem model override (`Totem.cpp:73-74`).
    if racial_totem_display_id != 0 {
        display_id = racial_totem_display_id;
    }

    let base_hp = if damage > 0 {
        damage as u64
    } else {
        u64::from(caster_level).saturating_mul(5).max(5)
    };
    creature.unit_mut().set_max_health(base_hp);
    creature.unit_mut().set_health(base_hp);
    let faction = if props.faction > 0 {
        props.faction as u32
    } else {
        caster_faction
    };
    creature.set_ai_identity_runtime(display_id, faction, 0, 0);

    // Classify `TotemType::Active` vs `TotemType::Passive` (`Totem.cpp:83-85`).
    let spell_0 = template_spells[0];
    let spell_0_info = (spell_0 != 0)
        .then(|| spell_store.and_then(|s| s.get(spell_0 as i32)))
        .flatten();
    let totem_type = if spell_0_info.is_some_and(|info| info.cast_time_ms > 0) {
        TotemType::Active
    } else {
        TotemType::Passive
    };
    let active_spell_range_cm = if totem_type == TotemType::Active && spell_0 != 0 {
        resolve_spell_max_range_cm_like_cpp(
            spell_0 as i32,
            spell_difficulty_id,
            spell_store,
            diff_store,
            range_store,
        )
    } else {
        DEFAULT_ACTIVE_TOTEM_RANGE_CM_LIKE_CPP
    };

    creature.runtime_like_cpp_mut().totem_runtime_like_cpp = Some(CreatureTotemRuntimeLikeCpp {
        totem_type,
        owner_guid: caster_guid,
        slot_index,
        duration_ms,
        created_by_spell_id: spell_id,
        victim_guid: None,
        cast_cooldown_ms: 0,
        active_spell_range_cm,
    });

    // Build `Totem::InitSummon` passive area auras (`Totem.cpp:90-98`).
    let mut init_area_auras: Vec<OwnedUnitAreaAuraLikeCpp> = Vec::new();
    let mut init_spell_ids = Vec::new();
    if totem_type == TotemType::Passive && spell_0 != 0 {
        init_spell_ids.push(spell_0 as i32);
    }
    if template_spells[1] != 0 {
        init_spell_ids.push(template_spells[1] as i32);
    }
    for totem_spell_id in init_spell_ids {
        if let Some(owned) = build_totem_owned_area_aura_like_cpp(
            totem_spell_id,
            spell_difficulty_id,
            totem_guid,
            cast_id,
            duration_ms,
            spell_store,
            diff_store,
            radius_store,
        ) {
            creature
                .unit_mut()
                .subsystems_mut()
                .auras
                .register_owned_unit_area_aura_like_cpp(owned.clone());
            init_area_auras.push(owned);
        }
    }

    // 5. Add totem to map and bind `owner.summon_slots[slot_index]`.
    {
        let core = host.core();
        let mut manager = core.canonical_map_manager.as_ref()?.lock().ok()?;
        let map = manager.find_map_mut(map_id, instance_id)?.map_mut();
        let record = MapObjectRecord::new_creature(creature).ok()?;
        map.add_map_object_record_to_map_like_cpp(record).ok()?;
        if caster_guid.is_player()
            && (UNIT_SUMMON_SLOT_TOTEM..MAX_UNIT_TOTEM_SLOT).contains(&slot_index)
            && let Some(player) = map.get_typed_player_mut(caster_guid)
        {
            let _ = player
                .unit_mut()
                .subsystems_mut()
                .control
                .set_summon_slot(slot_index, totem_guid);
        }
    }

    // 6. Immediately apply passive totem area auras to owner & in-range party/raid members
    //    so post-cast state matches C++ `Totem::InitSummon` -> `CastSpell(this, GetSpell(), true)`!
    for owned in init_area_auras {
        apply_initial_totem_area_aura_targets_like_cpp(
            host,
            totem_guid,
            caster_guid,
            player_guid,
            spawn_pos,
            &owned,
        );
    }

    // 7. Refresh visibility AFTER `SMSG_TOTEM_CREATED` so `CreateObject` follows `TotemCreated`.
    host.force_update_visibility_with_catalogs_like_cpp(creature_spawn_catalogs)
        .await;
    Some(totem_guid)
}

fn resolve_totem_slot_like_cpp(
    map: &wow_map::Map,
    owner: &wow_entities::Unit,
    props_slot: i32,
) -> usize {
    if props_slot == SUMMON_SLOT_ANY_TOTEM {
        // C++ `Totem::FindUsableTotemSlot`: first empty slot in `1..5`, else oldest (smallest remaining duration).
        let slots = &owner.subsystems().control.summon_slots;
        for slot in UNIT_SUMMON_SLOT_TOTEM..MAX_UNIT_TOTEM_SLOT {
            if slots[slot].is_empty() {
                return slot;
            }
        }
        let mut oldest_slot = UNIT_SUMMON_SLOT_TOTEM;
        let mut min_remaining = i32::MAX;
        for slot in UNIT_SUMMON_SLOT_TOTEM..MAX_UNIT_TOTEM_SLOT {
            let rem = map
                .get_typed_creature(slots[slot])
                .and_then(|c| c.runtime_like_cpp().totem_runtime_like_cpp)
                .map_or(0, |t| t.duration_ms);
            if rem < min_remaining {
                min_remaining = rem;
                oldest_slot = slot;
            }
        }
        return oldest_slot;
    }
    if (UNIT_SUMMON_SLOT_TOTEM as i32..MAX_UNIT_TOTEM_SLOT as i32).contains(&props_slot) {
        props_slot as usize
    } else {
        0
    }
}

fn resolve_spell_max_range_cm_like_cpp(
    spell_id: i32,
    difficulty_id: u8,
    spell_store: Option<&wow_data::SpellStore>,
    diff_store: Option<&wow_data::DifficultyStore>,
    range_store: Option<&wow_data::SpellRangeStore>,
) -> u32 {
    let range_yards = spell_store
        .and_then(|s| s.range_index_for_difficulty_like_cpp(spell_id, difficulty_id, diff_store))
        .filter(|&idx| idx != 0)
        .and_then(|idx| range_store.and_then(|rs| rs.get(u32::from(idx))))
        .map(|entry| entry.range_max[0].max(entry.range_max[1]))
        .filter(|&r| r > 0.0);
    range_yards.map_or(DEFAULT_ACTIVE_TOTEM_RANGE_CM_LIKE_CPP, |r| {
        (r * 100.0).round().clamp(100.0, 20_000.0) as u32
    })
}

#[allow(clippy::too_many_arguments)]
fn build_totem_owned_area_aura_like_cpp(
    totem_spell_id: i32,
    difficulty_id: u8,
    totem_guid: ObjectGuid,
    cast_id: ObjectGuid,
    duration_ms: i32,
    spell_store: Option<&wow_data::SpellStore>,
    diff_store: Option<&wow_data::DifficultyStore>,
    radius_store: Option<&wow_data::SpellRadiusStore>,
) -> Option<OwnedUnitAreaAuraLikeCpp> {
    let store = spell_store?;
    let spell_info = store.get(totem_spell_id)?;
    let eff_slice = store
        .effects_for_difficulty_like_cpp(totem_spell_id, difficulty_id, diff_store)
        .unwrap_or_else(|| spell_info.effects());
    let mut effects = Vec::new();
    for eff in eff_slice {
        if !spell_effect_types::is_unit_area_aura_effect_like_cpp(eff.effect) {
            continue;
        }
        let r_idx_2 =
            store.effect_radius_index_2_like_cpp(totem_spell_id, difficulty_id, eff.effect_index);
        let r_idx = if eff.effect_radius_index_1 > 0 {
            eff.effect_radius_index_1
        } else {
            r_idx_2
        };
        let radius = wow_data::spell_effect_radius_like_cpp(r_idx, radius_store);
        let effective_radius = if radius > 0.0 { radius } else { 30.0 };
        effects.push(OwnedUnitAreaAuraEffectLikeCpp {
            effect_index: eff.effect_index,
            effect_type: eff.effect,
            aura_type: eff.effect_aura,
            amount: eff.calc_value_no_caster_like_cpp(),
            misc_value_1: eff.effect_misc_value_1,
            radius: effective_radius,
        });
    }
    if effects.is_empty() {
        return None;
    }
    Some(OwnedUnitAreaAuraLikeCpp {
        spell_id: totem_spell_id,
        difficulty_id,
        caster_guid: totem_guid,
        cast_id,
        spell_visual_id: 0,
        duration_ms,
        remaining_ms: (duration_ms > 0).then_some(duration_ms),
        update_target_map_timer_ms: UPDATE_TARGET_MAP_INTERVAL_MS_LIKE_CPP,
        disable_while_dead: true,
        death_persistent: false,
        effects,
        applied_targets: Vec::new(),
    })
}

/// C++ `Spell::EffectDestroyAllTotems` (`SPELL_EFFECT_DESTROY_ALL_TOTEMS = 110`,
/// `SpellEffects.cpp:4271-4306` — *Totemic Recall*):
/// destroys every occupied totem slot (`1..5`), sums each destroyed totem's `CreatedBySpell`
/// `POWER_MANA` cost, applies `ApplyPct(mana, refund_pct)`, and energizes the caster via
/// triggered spell `39104` (`SMSG_SPELL_ENERGIZE_LOG` + canonical power `VALUES` update).
pub(super) fn apply_destroy_all_totems_with_refund_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    caster_guid: ObjectGuid,
    player_guid: ObjectGuid,
    refund_pct: i32,
) {
    if caster_guid != player_guid {
        return;
    }
    let destroyed_spells = host
        .hub_mut()
        .destroy_all_represented_totems_returning_spells_like_cpp();
    if destroyed_spells.is_empty() {
        return;
    }

    let (total_mana, max_mana) = {
        let hub = host.hub_ref();
        let spell_store = hub.catalogs.spell_store();
        let (base_mana, max_mana) = host
            .core()
            .canonical_player_snapshot_like_cpp(|p| {
                let max_m = p.get_max_power(PowerType::Mana).max(0);
                let base_m = p.unit().data().base_mana.max(0);
                (if base_m > 0 { base_m } else { max_m }, max_m)
            })
            .unwrap_or((0, 0));
        let mut mana_sum: i64 = 0;
        if let Some(store) = spell_store {
            for created_spell_id in &destroyed_spells {
                if *created_spell_id <= 0 {
                    continue;
                }
                if let Some(info) = store.get(*created_spell_id) {
                    if let Some(cost) = info.power_costs.iter().find(|c| c.power_type == 0) {
                        let flat = i64::from(cost.mana_cost.max(0));
                        let pct_base = if cost.power_cost_pct > 0.0 {
                            (f64::from(base_mana) * f64::from(cost.power_cost_pct) / 100.0).trunc()
                                as i64
                        } else {
                            0
                        };
                        let pct_max = if cost.power_cost_max_pct > 0.0 {
                            (f64::from(max_mana) * f64::from(cost.power_cost_max_pct) / 100.0)
                                .trunc() as i64
                        } else {
                            0
                        };
                        mana_sum = mana_sum.saturating_add(flat + pct_base + pct_max);
                    }
                }
            }
        }
        (mana_sum, max_mana)
    };

    let refund = if refund_pct > 0 && total_mana > 0 && max_mana > 0 {
        ((total_mana.saturating_mul(i64::from(refund_pct))) / 100)
            .clamp(0, i64::from(i32::MAX)) as i32
    } else {
        0
    };

    if refund > 0 {
        let outcome = host
            .core()
            .mutate_canonical_player_like_cpp(|player| {
                let cur = player.get_power(PowerType::Mana);
                let max = player.get_max_power(PowerType::Mana);
                let next = cur.saturating_add(refund).clamp(0, max);
                player.unit_mut().set_power(PowerType::Mana, next);
                let update_pkt = unit_values_update_to_update_object(
                    player_guid,
                    player.unit().world().map_id() as u16,
                    &player.unit().values_update(),
                );
                (next - cur, update_pkt)
            });
        if let Some((applied, update_pkt)) = outcome {
            host.send_packet(&SpellEnergizeLog {
                target: player_guid,
                caster: player_guid,
                spell_id: SPELL_TOTEMIC_RECALL_ENERGIZE_LIKE_CPP,
                power_type: 0,
                amount: applied,
                over_energize: refund.saturating_sub(applied),
            });
            if let Some(pkt) = update_pkt {
                host.send_packet(&pkt);
            }
        }
    }

    debug!(
        account = host.core().account_id,
        destroyed = destroyed_spells.len(),
        refund,
        "EffectDestroyAllTotems processed"
    );
}
