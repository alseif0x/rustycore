// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ `Spell::CheckCast` / `Spell::CheckRange` / `Spell::CheckMovement`
//! prerequisites and movement interruption for active timed casts (#30).
//!
//! Reference: TrinityCore 3.4.3 `Spell.cpp` (`CheckCast` :5840-5889,
//! `CheckCasterAuras` :6726-6860, `CheckMovement` :6960-6986,
//! `CheckRange` / `GetMinMaxRange` :7064-7168) and `Unit.cpp`
//! (`GetMeleeRange` :664-668, `IsWithinBoundaryRadius` :670-678,
//! `CanCastSpellWhileMoving` :3131-3144).

use wow_constants::{
    InventoryType, ItemClass, SpellCastResult, UnitFlags, UnitFlags2, movement::MovementFlag,
};
use wow_core::{ObjectGuid, Position};
use wow_data::spell::{attributes, aura_types, cast_prerequisites, spell_effect_types};
use wow_entities::{LineOfSightOptions, SpellCastMetadata, WorldObject};
use wow_packet::packets::spell::{CastFailed, SpellCastVisual};

use super::SpellExecutionHostLikeCpp;

/// C++ `NOMINAL_MELEE_RANGE` (`ObjectDefines.h`).
const NOMINAL_MELEE_RANGE: f32 = 5.0;
/// C++ `MIN_MELEE_REACH` (`ObjectDefines.h`).
const MIN_MELEE_REACH: f32 = 2.0;
/// C++ `MAX_SPELL_RANGE_TOLERANCE` (`Spell.cpp:7074`).
const MAX_SPELL_RANGE_TOLERANCE: f32 = 5.0;
/// C++ `ATTACK_DISTANCE` / melee extra reach (`Unit.cpp:666`: `4.0f / 3.0f`).
const MELEE_RANGE_EXTRA: f32 = 4.0 / 3.0;
/// C++ moving caster+target range bonus (`Spell.cpp:7155`: `8.0f / 3.0f`).
const MOVING_RANGE_BONUS: f32 = 8.0 / 3.0;

/// C++ `TRIGGERED_IGNORE_EQUIPPED_ITEM_REQUIREMENT` (`SpellDefines.h:269`).
const TRIGGERED_IGNORE_EQUIPPED_ITEM_REQUIREMENT_LIKE_CPP: u32 = 0x0001_0000;
/// C++ `SPELL_ATTR8_REQUIRES_EQUIPPED_INV_TYPES` (`SharedDefines.h`).
const SPELL_ATTR8_REQUIRES_EQUIPPED_INV_TYPES_LIKE_CPP: u32 = 0x0010_0000;
const EQUIPMENT_SLOT_HEAD_LIKE_CPP: u8 = 0;
const EQUIPMENT_SLOT_SHOULDERS_LIKE_CPP: u8 = 2;
const EQUIPMENT_SLOT_CHEST_LIKE_CPP: u8 = 4;
const EQUIPMENT_SLOT_WAIST_LIKE_CPP: u8 = 5;
const EQUIPMENT_SLOT_LEGS_LIKE_CPP: u8 = 6;
const EQUIPMENT_SLOT_FEET_LIKE_CPP: u8 = 7;
const EQUIPMENT_SLOT_WRISTS_LIKE_CPP: u8 = 8;
const EQUIPMENT_SLOT_HANDS_LIKE_CPP: u8 = 9;
const EQUIPMENT_SLOT_MAINHAND_LIKE_CPP: u8 = 15;
const EQUIPMENT_SLOT_OFFHAND_LIKE_CPP: u8 = 16;

/// C++ `Player::HasItemFitToSpellRequirements` (`Player.cpp:24641-24704`) +
/// `Player::GetUseableItemByPos` (`Player.cpp:9199-9209`) for `Spell::CheckItems`
/// (`Spell.cpp:7305-7307`).
fn player_has_usable_equipped_item_for_spell_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    equipped: &wow_data::SpellEquippedItemsEntry,
    attributes8: u32,
    unit_flags: UnitFlags,
    unit_flags2: UnitFlags2,
) -> bool {
    if equipped.equipped_item_class < 0 {
        return true;
    }
    let hub = host.hub_ref();
    let catalogs = hub.catalogs;
    let slot_fits = |player: &wow_entities::Player, slot: u8| -> bool {
        let inv = player.inventory_runtime_like_cpp();
        let Some(slot_item) = inv.inventory_items().get(&slot) else {
            return false;
        };
        let Some(obj) = inv.item_objects().get(&slot_item.guid) else {
            return false;
        };
        if obj.is_broken() || !obj.container_guid().is_empty() || obj.slot() != slot {
            return false;
        }
        let inv_type = hub
            .item_template_inventory_type(slot_item.entry_id)
            .or(slot_item.inventory_type);
        let can_use = match slot {
            EQUIPMENT_SLOT_MAINHAND_LIKE_CPP => {
                let is_ranged = inv_type.is_some_and(|t| {
                    t == InventoryType::Ranged as u8 || t == InventoryType::RangedRight as u8
                });
                if is_ranged {
                    !unit_flags2.contains(UnitFlags2::DISARM_RANGED)
                } else {
                    !unit_flags.contains(UnitFlags::DISARMED)
                }
            }
            EQUIPMENT_SLOT_OFFHAND_LIKE_CPP => !unit_flags2.contains(UnitFlags2::DISARM_OFFHAND),
            _ => true,
        };
        can_use
            && catalogs
                .represented_item_fits_spell_requirements_like_cpp(slot_item.entry_id, equipped)
    };
    host.core()
        .with_owned_player_like_cpp(|player| match equipped.equipped_item_class {
            c if c == ItemClass::Weapon as i8 => {
                slot_fits(player, EQUIPMENT_SLOT_MAINHAND_LIKE_CPP)
                    || slot_fits(player, EQUIPMENT_SLOT_OFFHAND_LIKE_CPP)
            }
            c if c == ItemClass::Armor as i8 => {
                if attributes8 & SPELL_ATTR8_REQUIRES_EQUIPPED_INV_TYPES_LIKE_CPP != 0 {
                    [
                        EQUIPMENT_SLOT_HEAD_LIKE_CPP,
                        EQUIPMENT_SLOT_SHOULDERS_LIKE_CPP,
                        EQUIPMENT_SLOT_CHEST_LIKE_CPP,
                        EQUIPMENT_SLOT_WAIST_LIKE_CPP,
                        EQUIPMENT_SLOT_LEGS_LIKE_CPP,
                        EQUIPMENT_SLOT_FEET_LIKE_CPP,
                        EQUIPMENT_SLOT_WRISTS_LIKE_CPP,
                        EQUIPMENT_SLOT_HANDS_LIKE_CPP,
                    ]
                    .into_iter()
                    .all(|slot| slot_fits(player, slot))
                } else {
                    slot_fits(player, EQUIPMENT_SLOT_OFFHAND_LIKE_CPP)
                        || (EQUIPMENT_SLOT_HEAD_LIKE_CPP..EQUIPMENT_SLOT_MAINHAND_LIKE_CPP)
                            .any(|slot| slot_fits(player, slot))
                }
            }
            _ => false,
        })
        .unwrap_or(true)
}

#[inline]
fn get_melee_range_like_cpp(caster_reach: f32, target_reach: f32) -> f32 {
    (caster_reach + target_reach + MELEE_RANGE_EXTRA).max(NOMINAL_MELEE_RANGE)
}

#[inline]
fn is_resurrection_spell_like_cpp(spell_info: &wow_data::SpellInfo) -> bool {
    let is_res_effect = |effect: u32| {
        matches!(
            effect,
            spell_effect_types::SPELL_EFFECT_RESURRECT
                | spell_effect_types::SPELL_EFFECT_SELF_RESURRECT
                | spell_effect_types::SPELL_EFFECT_RESURRECT_PET
                | spell_effect_types::SPELL_EFFECT_RESURRECT_NEW
                | spell_effect_types::SPELL_EFFECT_RESURRECT_WITH_AURA
        )
    };
    is_res_effect(spell_info.effect_type)
        || spell_info
            .effects()
            .iter()
            .any(|effect| is_res_effect(effect.effect))
}

fn send_cast_failed<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    cast_id: ObjectGuid,
    spell_id: i32,
    visual: &SpellCastVisual,
    reason: SpellCastResult,
) {
    host.send_packet(&CastFailed {
        cast_id,
        spell_id,
        visual: visual.clone(),
        reason: reason as i32,
        fail_arg1: 0,
        fail_arg2: 0,
    });
}

/// C++ `Unit::CanCastSpellWhileMoving` (`Unit.cpp:3131-3144`).
pub fn player_can_cast_spell_while_moving_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    spell_id: i32,
    difficulty_id: u8,
) -> bool {
    let hub = host.hub_ref();
    let Some(auras) = hub.resolved_player_visible_auras_like_cpp() else {
        return false;
    };
    let Some(spell_store) = hub.catalogs.spell_store() else {
        return false;
    };
    let difficulties = hub.catalogs.difficulty_store().map(AsRef::as_ref);
    let spell_class_options = hub.catalogs.spell_class_options_store().map(AsRef::as_ref);
    let target_family = spell_class_options.and_then(|store| {
        wow_data::spell::resolve_spell_family(store, spell_id, difficulty_id, difficulties).ok()
    });

    for aura in auras.values() {
        if aura.effect_mask == 0 {
            continue;
        }
        let effects = spell_store
            .effects_for_difficulty_like_cpp(aura.spell_id, aura.difficulty_id, difficulties)
            .or_else(|| spell_store.get(aura.spell_id).map(|info| info.effects()));
        let Some(effects) = effects else {
            continue;
        };
        let aura_family = spell_class_options.and_then(|store| {
            wow_data::spell::resolve_spell_family(
                store,
                aura.spell_id,
                aura.difficulty_id,
                difficulties,
            )
            .ok()
        });
        for effect in effects {
            if effect.effect_index >= 32 || (aura.effect_mask & (1u32 << effect.effect_index)) == 0
            {
                continue;
            }
            if effect.effect_aura == aura_types::SPELL_AURA_CAST_WHILE_WALKING_ALL {
                return true;
            }
            if effect.effect_aura == aura_types::SPELL_AURA_CAST_WHILE_WALKING {
                let mask = effect.effect_spell_class_mask;
                if mask == [0; 4] {
                    return true;
                }
                if let (Some((aura_fam, _)), Some((spell_fam, spell_mask))) =
                    (aura_family, target_family)
                {
                    if aura_fam == spell_fam
                        && (0..4).any(|word| (mask[word] & spell_mask[word]) != 0)
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Evaluate C++ `Spell::CheckCast` prerequisites not yet covered by death,
/// focus, mount, or power gates:
/// - Caster CC flags (`Stunned`, `Confused`, `Fleeing`, `Silenced`, `Pacified`)
/// - Movement gate for timed casts (`Moving`)
/// - Target alive check (`TargetsDead`)
/// - Range (`OutOfRange`, including melee reach, ranged min-range, moving bonus,
///   launch 10% tolerance up to 5yd, and ground destination distance)
/// - Facing (`UnitNotInfront`, respecting `IsWithinBoundaryRadius`)
/// - Line of Sight (`LineOfSight`, respecting `SPELL_ATTR2_IGNORE_LINE_OF_SIGHT`)
///
/// Sends `SMSG_CAST_FAILED` and returns `false` on gameplay rejection.
/// Gracefully passes through when canonical map/catalog authorities are absent
/// in minimal synthetic test fixtures.
#[allow(clippy::too_many_arguments)]
pub fn check_client_cast_prerequisites_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_info: &wow_data::SpellInfo,
    cast_id: ObjectGuid,
    visual: &SpellCastVisual,
    target_guid: ObjectGuid,
    dst_pos: Option<Position>,
    cast_time_ms: u32,
    strict: bool,
    metadata: SpellCastMetadata,
) -> bool {
    if metadata.trigger_cast_flags_like_cpp & wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP != 0 {
        return true;
    }
    if !metadata.from_client && !metadata.server_normal_cast_like_cpp {
        return true;
    }

    let Some(player_guid) = host.player_guid() else {
        return true;
    };
    let caster_guid = metadata.caster_guid_override.unwrap_or(player_guid);
    if caster_guid != player_guid || !caster_guid.is_player() {
        return true;
    }

    let difficulty_id = metadata
        .actual_spell_difficulty_id_like_cpp
        .unwrap_or_else(|| host.core().current_map_difficulty_id_like_cpp());

    let (
        attributes,
        prevention_type,
        school_mask,
        cast_interrupt_flags,
        facing_caster_flags,
        range_entry,
    ) = {
        let hub = host.hub_ref();
        let difficulties = hub.catalogs.difficulty_store().map(AsRef::as_ref);
        let spell_store = hub.catalogs.spell_store();
        let attributes = spell_store
            .and_then(|store| {
                store.misc_attributes_for_difficulty_like_cpp(
                    spell_info.spell_id,
                    difficulty_id,
                    difficulties,
                )
            })
            .unwrap_or([0; 15]);
        let prevention_type = spell_store
            .and_then(|store| {
                u32::try_from(spell_info.spell_id).ok().and_then(|id| {
                    store
                        .prevention_type_at_difficulty_like_cpp(id, difficulty_id, difficulties)
                        .ok()
                })
            })
            .unwrap_or(0);
        let school_mask = spell_store
            .and_then(|store| {
                store
                    .hit_metadata_for_difficulty_like_cpp(
                        spell_info.spell_id,
                        difficulty_id,
                        difficulties,
                    )
                    .map(|meta| u32::from(meta.school_mask))
            })
            .unwrap_or(0);
        let cast_interrupt_flags = spell_store
            .map(|store| {
                store.cast_interrupt_flags_for_difficulty_like_cpp(
                    spell_info.spell_id,
                    difficulty_id,
                    difficulties,
                )
            })
            .unwrap_or(0);
        let facing_caster_flags = spell_store
            .map(|store| store.facing_caster_flags_like_cpp(spell_info.spell_id))
            .unwrap_or(0);
        let range_index = spell_store
            .and_then(|store| {
                store.range_index_for_difficulty_like_cpp(
                    spell_info.spell_id,
                    difficulty_id,
                    difficulties,
                )
            })
            .filter(|&index| index != 0)
            .or_else(|| {
                let spell_id = u32::try_from(spell_info.spell_id).ok()?;
                hub.catalogs
                    .spell_catalogs
                    .spell_misc_store()?
                    .get(spell_id)
                    .map(|misc| misc.range_index)
                    .filter(|&index| index != 0)
            });
        let range_entry = range_index.and_then(|index| {
            hub.catalogs
                .spell_catalogs
                .spell_range_store()?
                .get(u32::from(index))
                .cloned()
        });
        (
            attributes,
            prevention_type,
            school_mask,
            cast_interrupt_flags,
            facing_caster_flags,
            range_entry,
        )
    };

    if attributes[0] & attributes::SPELL_ATTR0_PASSIVE != 0 {
        return true;
    }

    // 1. Caster CC flags, school lockout, and movement state from canonical Player.
    let Some((unit_flags, unit_flags2, movement_flags, school_locked)) =
        host.core().with_owned_player_like_cpp(|player| {
            let unit = player.unit();
            let check_school_lock = school_mask != 0
                && (prevention_type & 1 != 0 || (prevention_type == 0 && (school_mask & !1) != 0));
            let locked = check_school_lock
                && unit
                    .subsystems()
                    .spells
                    .history
                    .is_school_locked(school_mask, wow_world_core::session::unix_now_ms_like_cpp());
            (
                unit.unit_flags_like_cpp(),
                unit.unit_flags2_like_cpp(),
                unit.movement_flags_like_cpp(),
                locked,
            )
        })
    else {
        return true;
    };

    if school_locked {
        send_cast_failed(
            host,
            cast_id,
            spell_info.spell_id,
            visual,
            SpellCastResult::NotReady,
        );
        return false;
    }

    if unit_flags.contains(UnitFlags::STUNNED)
        && attributes[5] & attributes::SPELL_ATTR5_ALLOW_WHILE_STUNNED == 0
    {
        send_cast_failed(
            host,
            cast_id,
            spell_info.spell_id,
            visual,
            SpellCastResult::Stunned,
        );
        return false;
    }
    if unit_flags.contains(UnitFlags::CONFUSED)
        && attributes[5] & attributes::SPELL_ATTR5_ALLOW_WHILE_CONFUSED == 0
    {
        send_cast_failed(
            host,
            cast_id,
            spell_info.spell_id,
            visual,
            SpellCastResult::Confused,
        );
        return false;
    }
    if unit_flags.contains(UnitFlags::FLEEING)
        && attributes[5] & attributes::SPELL_ATTR5_ALLOW_WHILE_FLEEING == 0
    {
        send_cast_failed(
            host,
            cast_id,
            spell_info.spell_id,
            visual,
            SpellCastResult::Fleeing,
        );
        return false;
    }
    if unit_flags.contains(UnitFlags::SILENCED)
        && prevention_type & cast_prerequisites::SPELL_PREVENTION_TYPE_SILENCE != 0
    {
        send_cast_failed(
            host,
            cast_id,
            spell_info.spell_id,
            visual,
            SpellCastResult::Silenced,
        );
        return false;
    }
    if unit_flags.contains(UnitFlags::PACIFIED)
        && prevention_type & cast_prerequisites::SPELL_PREVENTION_TYPE_PACIFY != 0
    {
        send_cast_failed(
            host,
            cast_id,
            spell_info.spell_id,
            visual,
            SpellCastResult::Pacified,
        );
        return false;
    }
    if unit_flags2.contains(UnitFlags2::NO_ACTIONS)
        && prevention_type & cast_prerequisites::SPELL_PREVENTION_TYPE_NO_ACTIONS != 0
    {
        send_cast_failed(
            host,
            cast_id,
            spell_info.spell_id,
            visual,
            SpellCastResult::NoActions,
        );
        return false;
    }

    // 1a. Shapeshift form & stealth gate (C++ `Spell::CheckCast`, `Spell.cpp:5744-5768`).
    if let Some(reason) = super::shapeshift_checks::check_player_shapeshift_and_stealth_like_cpp(
        host,
        spell_info.spell_id,
        strict,
        metadata,
        &attributes,
    ) {
        send_cast_failed(host, cast_id, spell_info.spell_id, visual, reason);
        return false;
    }

    // 1b. Equipped item & disarm gate (C++ `Spell::CheckItems`, `Spell.cpp:7305-7307`).
    if !target_guid.is_item()
        && metadata.trigger_cast_flags_like_cpp
            & TRIGGERED_IGNORE_EQUIPPED_ITEM_REQUIREMENT_LIKE_CPP
            == 0
        && let Some(equipped) = host
            .hub_ref()
            .catalogs
            .spell_catalogs
            .spell_equipped_items_store
            .as_deref()
            .and_then(|store| {
                store
                    .entry_for_spell_id_like_cpp(spell_info.spell_id)
                    .cloned()
            })
        && !player_has_usable_equipped_item_for_spell_like_cpp(
            host,
            &equipped,
            attributes[8],
            unit_flags,
            unit_flags2,
        )
    {
        send_cast_failed(
            host,
            cast_id,
            spell_info.spell_id,
            visual,
            SpellCastResult::EquippedItemClass,
        );
        return false;
    }

    // 2. Movement gate (C++ `Spell::CheckMovement`, `Spell.cpp:6960-6986`).
    if cast_time_ms > 0
        && cast_interrupt_flags & cast_prerequisites::SPELL_INTERRUPT_FLAG_MOVEMENT != 0
        && movement_flags.intersects(MovementFlag::MASK_MOVING)
        && !player_can_cast_spell_while_moving_like_cpp(host, spell_info.spell_id, difficulty_id)
    {
        send_cast_failed(
            host,
            cast_id,
            spell_info.spell_id,
            visual,
            SpellCastResult::Moving,
        );
        return false;
    }

    // 3. Target alive, range, facing, and LOS under one brief canonical Map lock.
    let map_failure = check_map_target_range_facing_los_like_cpp(
        host,
        spell_info,
        caster_guid,
        target_guid,
        dst_pos,
        cast_time_ms,
        strict,
        metadata,
        &attributes,
        facing_caster_flags,
        range_entry.as_ref(),
    );

    if let Some(reason) = map_failure {
        send_cast_failed(host, cast_id, spell_info.spell_id, visual, reason);
        return false;
    }

    // 3b. Combat-resurrection cast-time gate (`SpellInfo::CheckTarget`, `SpellInfo.cpp:2320-2325`).
    // Checked strictly outside `MapManager` to keep `MapManager` and `INSTANCE_SCRIPT_REGISTRY` non-nested.
    if attributes[8] & attributes::SPELL_ATTR8_ENFORCE_IN_COMBAT_RESSURECTION_LIMIT != 0
        && let Some(key) = host.core().current_canonical_player_map_key_like_cpp()
        && let Ok(map_id) = u16::try_from(key.map_id)
        && wow_world_core::combat_res_probe::is_combat_resurrection_exhausted_like_cpp(
            map_id,
            key.instance_id,
        )
    {
        send_cast_failed(
            host,
            cast_id,
            spell_info.spell_id,
            visual,
            SpellCastResult::TargetCannotBeResurrected,
        );
        return false;
    }

    // 3c. Dual-spec switch cast-time gate (`Spell::CheckCast`, `Spell.cpp:6446-6457`).
    if super::talent_spec_signals::is_talent_spec_select_blocked_by_bg_like_cpp(
        spell_info,
        player_guid,
    ) {
        send_cast_failed(
            host,
            cast_id,
            spell_info.spell_id,
            visual,
            SpellCastResult::NotInBattleground,
        );
        return false;
    }

    if strict
        && metadata.from_client
        && !host.check_client_reagents_like_cpp(spell_info, cast_id, visual, metadata)
    {
        return false;
    }

    true
}

/// Evaluate whether a normal client spell is currently on cooldown using
/// canonical `SpellHistory` (school lockout, per-spell cooldown, category
/// cooldown, aura modifiers, and charges), falling back to legacy
/// `last_cast_time_per_spell` when `SpellHistory.cooldowns_loaded` is false.
pub fn client_spell_on_cooldown_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    spell: &wow_data::SpellInfo,
) -> Option<bool> {
    let hub = host.hub_ref();
    if let Some(spell_store) = hub.catalogs.spell_store() {
        let difficulty_id = hub.core.current_map_difficulty_id_like_cpp();
        let difficulties = hub.catalogs.difficulty_store().map(AsRef::as_ref);
        let categories = hub.catalogs.spell_catalogs.spell_category_store.as_deref();
        if let Some(serverside_spells) = hub
            .catalogs
            .spell_catalogs
            .serverside_spell_store
            .as_deref()
        {
            if let Some(Ok(ready)) = hub.core.with_owned_player_like_cpp(|player| {
                crate::server_normal_cooldown_ready_like_cpp(
                    player,
                    spell,
                    difficulty_id,
                    SpellCastMetadata {
                        actual_spell_difficulty_id_like_cpp: Some(difficulty_id),
                        ..SpellCastMetadata::default()
                    },
                    spell_store,
                    serverside_spells,
                    hub.catalogs.spell_class_options_store().map(AsRef::as_ref),
                    difficulties,
                    hub.catalogs.items.effect_store.as_deref(),
                    categories,
                )
            }) {
                return Some(!ready);
            }
        }
        if let Ok(spell_id_u32) = u32::try_from(spell.spell_id) {
            let category_id = spell_store
                .category_id_at_difficulty(spell_id_u32, difficulty_id, difficulties)
                .unwrap_or(0);
            let charge_category_id = spell_store
                .charge_category_id_at_difficulty_like_cpp(
                    spell_id_u32,
                    difficulty_id,
                    difficulties,
                )
                .unwrap_or(0);
            let now_ms = wow_world_core::session::unix_now_ms_like_cpp();
            if let Some(Some(blocked)) = hub.core.with_owned_player_like_cpp(|player| {
                let history = &player.unit().subsystems().spells.history;
                if !history.cooldowns_loaded {
                    return None;
                }
                if history.remaining_cooldown_ms(spell_id_u32, category_id, now_ms) > 0 {
                    return Some(true);
                }
                if charge_category_id != 0 && history.charges_loaded {
                    let max_charges = categories
                        .and_then(|store| store.get(charge_category_id))
                        .map_or(0, |cat| i32::from(cat.max_charges));
                    if max_charges > 0 && !history.has_charge(charge_category_id, max_charges) {
                        return Some(true);
                    }
                }
                Some(false)
            }) {
                if blocked {
                    return Some(true);
                }
            }
        }
    }
    if spell.recovery_time_ms == 0 {
        return Some(false);
    }
    let (state, hub) = host.split_spell_state_ref();
    Some(
        state
            .spell_last_cast_time_like_cpp(hub, spell.spell_id)?
            .is_some_and(|at| at.elapsed().as_millis() < u128::from(spell.recovery_time_ms)),
    )
}

#[allow(clippy::too_many_arguments)]
fn check_map_target_range_facing_los_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    spell_info: &wow_data::SpellInfo,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    dst_pos: Option<Position>,
    cast_time_ms: u32,
    strict: bool,
    metadata: SpellCastMetadata,
    attributes: &[u32; 15],
    facing_caster_flags: u8,
    range_entry: Option<&wow_data::SpellRangeEntry>,
) -> Option<SpellCastResult> {
    let core = host.core();
    let handle = core.player_handle_like_cpp?;
    // Read difficulty and catalog handles BEFORE acquiring `canonical_map_manager`
    // (`current_map_difficulty_id_like_cpp` locks `canonical_map_manager`).
    let difficulty_id = metadata
        .actual_spell_difficulty_id_like_cpp
        .unwrap_or_else(|| core.current_map_difficulty_id_like_cpp());
    let spell_store = host.hub_ref().catalogs.spell_store();
    let difficulty_store = host
        .hub_ref()
        .catalogs
        .difficulty_store()
        .map(AsRef::as_ref);

    let manager = core.canonical_map_manager.as_ref()?.lock().ok()?;
    let wow_map::PlayerResidenceLikeCpp::Active(key) = manager.player_residence_like_cpp(handle)?
    else {
        return None;
    };
    let map = manager.find_map(key.map_id, key.instance_id)?.map();
    let caster_player = map.get_typed_player(caster_guid)?;
    let caster_unit = caster_player.unit();
    let caster_world = caster_unit.world();
    let caster_mov = caster_unit.movement_flags_like_cpp();

    let player_has_prevent_resurrection = |player: &wow_entities::Player| -> bool {
        let auras = &player.unit().subsystems().auras;
        if auras
            .has_aura_type_like_cpp(wow_data::spell::aura_types::SPELL_AURA_PREVENT_RESURRECTION)
        {
            return true;
        }
        spell_store.is_some_and(|store| {
            auras.runtime_applications_like_cpp().values().any(|app| {
                let eff_diff = if app.difficulty_id != 0 {
                    app.difficulty_id
                } else {
                    difficulty_id
                };
                store
                    .effects_for_difficulty_like_cpp(app.spell_id, eff_diff, difficulty_store)
                    .is_some_and(|effs| {
                        effs.iter().any(|eff| {
                            1_u32
                                .checked_shl(eff.effect_index)
                                .is_some_and(|bit| app.effect_mask & bit != 0)
                                && eff.effect_aura
                                    == wow_data::spell::aura_types::SPELL_AURA_PREVENT_RESURRECTION
                        })
                    })
            })
        })
    };
    let caster_prevents_resurrection = player_has_prevent_resurrection(caster_player);

    struct TargetUnitView<'a> {
        world: &'a WorldObject,
        alive: bool,
        bounding_radius: f32,
        moving: bool,
        walking: bool,
        is_player: bool,
        prevents_resurrection: bool,
    }

    let target_unit: Option<TargetUnitView<'_>> =
        if !target_guid.is_empty() && target_guid != caster_guid {
            if target_guid.is_player() {
                map.get_typed_player(target_guid).map(|player| {
                    let unit = player.unit();
                    let flags = unit.movement_flags_like_cpp();
                    TargetUnitView {
                        world: unit.world(),
                        alive: unit.is_alive(),
                        bounding_radius: unit.data().bounding_radius,
                        moving: flags.intersects(MovementFlag::MASK_MOVING),
                        walking: flags.contains(MovementFlag::WALKING),
                        is_player: true,
                        prevents_resurrection: player_has_prevent_resurrection(player),
                    }
                })
            } else if target_guid.is_creature_or_vehicle() {
                map.get_typed_creature(target_guid).map(|creature| {
                    let unit = creature.unit();
                    let flags = unit.movement_flags_like_cpp();
                    TargetUnitView {
                        world: unit.world(),
                        alive: unit.is_alive(),
                        bounding_radius: unit.data().bounding_radius,
                        moving: flags.intersects(MovementFlag::MASK_MOVING),
                        walking: flags.contains(MovementFlag::WALKING),
                        is_player: false,
                        prevents_resurrection: false,
                    }
                })
            } else if target_guid.is_pet() {
                map.get_typed_pet(target_guid).map(|pet| {
                    let unit = pet.creature().unit();
                    let flags = unit.movement_flags_like_cpp();
                    TargetUnitView {
                        world: unit.world(),
                        alive: unit.is_alive(),
                        bounding_radius: unit.data().bounding_radius,
                        moving: flags.intersects(MovementFlag::MASK_MOVING),
                        walking: flags.contains(MovementFlag::WALKING),
                        is_player: false,
                        prevents_resurrection: false,
                    }
                })
            } else {
                None
            }
        } else {
            None
        };

    // Dead target check (C++ `SpellInfo::CheckTarget`).
    if let Some(target) = &target_unit {
        if !target.alive
            && attributes[2] & attributes::SPELL_ATTR2_ALLOW_DEAD_TARGET == 0
            && !is_resurrection_spell_like_cpp(spell_info)
        {
            return Some(SpellCastResult::TargetsDead);
        }
    }
    // C++ `SpellInfo::CheckTarget` (`SpellInfo.cpp:2316-2318`):
    // `SPELL_AURA_PREVENT_RESURRECTION (314)` blocks resurrection spells unless
    // `SPELL_ATTR7_BYPASS_NO_RESURRECT_AURA` is set.
    if is_resurrection_spell_like_cpp(spell_info)
        && attributes[7] & attributes::SPELL_ATTR7_BYPASS_NO_RESURRECT_AURA == 0
    {
        let target_blocked = target_unit
            .as_ref()
            .map_or(caster_prevents_resurrection, |t| t.prevents_resurrection);
        if target_blocked {
            return Some(SpellCastResult::TargetCannotBeResurrected);
        }
    }

    // Range & facing check (C++ `Spell::CheckRange`, `Spell.cpp:7064-7168`).
    if strict || cast_time_ms > 0 {
        if let Some(range) = range_entry {
            let positive = wow_data::represented_spell_is_positive_like_cpp(spell_info);
            let idx = usize::from(positive);
            let caster_reach = caster_world.combat_reach();
            let target_reach = target_unit
                .as_ref()
                .map_or(caster_reach, |t| t.world.combat_reach());

            let mut range_mod = 0.0_f32;
            let mut min_range = 0.0_f32;
            let mut max_range = 0.0_f32;

            if range.flags & cast_prerequisites::SPELL_RANGE_MELEE != 0 {
                range_mod = get_melee_range_like_cpp(caster_reach, target_reach);
            } else {
                let melee_range = if range.flags & cast_prerequisites::SPELL_RANGE_RANGED != 0 {
                    get_melee_range_like_cpp(caster_reach, target_reach)
                } else {
                    0.0
                };
                min_range = range.range_min[idx] + melee_range;
                max_range = range.range_max[idx];
                if target_unit.is_some() {
                    range_mod = caster_reach + target_reach;
                    if min_range > 0.0 && range.flags & cast_prerequisites::SPELL_RANGE_RANGED == 0
                    {
                        min_range += range_mod;
                    }
                }
            }

            if let Some(target) = &target_unit {
                let caster_moving = caster_mov.intersects(MovementFlag::MASK_MOVING);
                let caster_walking = caster_mov.contains(MovementFlag::WALKING);
                if caster_moving
                    && target.moving
                    && !caster_walking
                    && !target.walking
                    && ((range.flags & cast_prerequisites::SPELL_RANGE_MELEE != 0)
                        || target.is_player)
                {
                    range_mod += MOVING_RANGE_BONUS;
                }
            }

            if attributes[0] & attributes::SPELL_ATTR0_USES_RANGED_SLOT != 0
                && let Some((entry, false, _)) =
                    crate::player_cast_session::equipped_slot_item_state_like_cpp(
                        caster_player,
                        wow_entities::EQUIPMENT_SLOT_RANGED,
                    )
                && let Some(mod_range) = host
                    .hub_ref()
                    .catalogs
                    .items
                    .stats_store
                    .as_deref()
                    .and_then(|s| s.ranged_mod_range_like_cpp(entry))
                && mod_range > 0.0
            {
                max_range *= mod_range * 0.01;
            }
            max_range += range_mod;

            if range.flags != cast_prerequisites::SPELL_RANGE_MELEE && !strict {
                max_range += (max_range * 0.1).min(MAX_SPELL_RANGE_TOLERANCE);
            }

            if let Some(target) = &target_unit {
                let dist = caster_world.exact_distance(target.world);
                if dist > max_range {
                    return Some(SpellCastResult::OutOfRange);
                }
                if min_range > 0.0 && dist < min_range {
                    return Some(SpellCastResult::OutOfRange);
                }
                if facing_caster_flags & cast_prerequisites::SPELL_FACING_FLAG_INFRONT != 0
                    && !caster_world.has_in_arc(std::f32::consts::PI, target.world, MIN_MELEE_REACH)
                    && dist > target.bounding_radius.max(MIN_MELEE_REACH)
                {
                    return Some(SpellCastResult::UnitNotInfront);
                }
            }

            if let Some(dst) = dst_pos {
                if !metadata.request_has_trajectory_like_cpp {
                    let dist = caster_world.position().distance(&dst);
                    if dist > max_range {
                        return Some(SpellCastResult::OutOfRange);
                    }
                    if min_range > 0.0 && dist < min_range {
                        return Some(SpellCastResult::OutOfRange);
                    }
                }
            }
        }
    }

    // Line of Sight check (C++ `Spell::CheckCast`, `Spell.cpp:5879-5889`).
    if attributes[2] & attributes::SPELL_ATTR2_IGNORE_LINE_OF_SIGHT == 0 {
        if let Some(target) = &target_unit {
            let map_los =
                caster_world.is_within_los_in_map(target.world, map, LineOfSightOptions::default());
            let terrain_los = core.live_terrain.as_ref().is_none_or(|terrain| {
                terrain.is_within_los_like_cpp(key.map_id, caster_world, target.world)
            });
            if !map_los || !terrain_los {
                return Some(SpellCastResult::LineOfSight);
            }
        }
        if let Some(dst) = dst_pos {
            let map_los = caster_world.is_within_los(dst, map, LineOfSightOptions::default());
            let terrain_los = core.live_terrain.as_ref().is_none_or(|terrain| {
                terrain.is_within_los_to_position_like_cpp(key.map_id, caster_world, dst)
            });
            if !map_los || !terrain_los {
                return Some(SpellCastResult::LineOfSight);
            }
        }
    }

    None
}

/// Interrupt an active timed player cast or channeled spell when movement begins
/// and the spell carries `SpellInterruptFlags::Movement` (for casts) or
/// `SpellAuraInterruptFlags::Moving` (for channels) without an active
/// `CastWhileWalking` aura (C++ `WorldSession::HandleMovementOpcode` ->
/// `Unit::InterruptNonMeleeSpells` / `Spell::CheckMovement`).
pub fn interrupt_active_player_cast_on_movement_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
) -> bool {
    let mut interrupted_any = false;

    // 1. Active preparing cast (`SpellInterruptFlags::Movement`).
    let active_info = host
        .mutate_cast_execution_like_cpp(|state| {
            state.active.as_ref().map(|cast| {
                (
                    cast.spell_id,
                    cast.cast_time_ms,
                    cast.metadata.actual_spell_difficulty_id_like_cpp,
                )
            })
        })
        .flatten();
    if let Some((spell_id, cast_time_ms, actual_difficulty_id)) = active_info
        && cast_time_ms > 0
    {
        let difficulty_id = actual_difficulty_id
            .unwrap_or_else(|| host.core().current_map_difficulty_id_like_cpp());
        let has_movement_interrupt = {
            let hub = host.hub_ref();
            let difficulties = hub.catalogs.difficulty_store().map(AsRef::as_ref);
            hub.catalogs.spell_store().is_some_and(|store| {
                store.cast_interrupt_flags_for_difficulty_like_cpp(
                    spell_id,
                    difficulty_id,
                    difficulties,
                ) & cast_prerequisites::SPELL_INTERRUPT_FLAG_MOVEMENT
                    != 0
            })
        };
        if has_movement_interrupt
            && !player_can_cast_spell_while_moving_like_cpp(host, spell_id, difficulty_id)
            && let Some(cast) = host
                .mutate_cast_execution_like_cpp(|state| state.take_interrupted_cast(None))
                .flatten()
        {
            let (spell_state, mut hub) = host.split_spell_state_mut();
            spell_state.publish_player_cast_interruption_like_cpp(&mut hub, cast);
            interrupted_any = true;
        }
    }

    // 2. Active channeled spell (`SpellAuraInterruptFlags::Moving`).
    let channel_info = host
        .mutate_cast_execution_like_cpp(|state| {
            state.active_channel.as_ref().map(|ch| {
                (
                    ch.spell_id,
                    ch.channel_interrupt_flags[0],
                    ch.metadata.actual_spell_difficulty_id_like_cpp,
                )
            })
        })
        .flatten();
    if let Some((spell_id, channel_flags0, actual_difficulty_id)) = channel_info
        && channel_flags0 & cast_prerequisites::SPELL_AURA_INTERRUPT_FLAG_MOVING != 0
    {
        let difficulty_id = actual_difficulty_id
            .unwrap_or_else(|| host.core().current_map_difficulty_id_like_cpp());
        if !player_can_cast_spell_while_moving_like_cpp(host, spell_id, difficulty_id)
            && super::channel_and_missile::finish_or_cancel_active_channel_like_cpp(host, None)
        {
            interrupted_any = true;
        }
    }

    interrupted_any
}
