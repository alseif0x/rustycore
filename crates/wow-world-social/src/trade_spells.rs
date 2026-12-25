// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Trade-window proposed spell/enchantment validation and post-commit execution
//! (`TradeHandler.cpp:358-427, 514-518`, `SpellEffects.cpp:2346-2526`, `#1481`).

use wow_constants::{EnchantmentSlot, ItemUpdateState, SpellCastResult, UnitFlags};
use wow_core::ObjectGuid;
use wow_core::guid::HighGuid;
use wow_data::spell::{attributes, spell_effect_types};
use wow_data::{DifficultyStore, ItemStatsStore, SpellStore};
use wow_entities::{Player, TradeTakenItemLikeCpp};
use wow_packet::ServerPacket;
use wow_packet::packets::item::EnchantmentLog;
use wow_packet::packets::spell::{
    CastFailed, SpellCastData, SpellCastVisual, SpellGoPkt, SpellTargetData,
};
use wow_packet::packets::update::UpdateObject;

use crate::trade_contents::TRADE_SLOT_NONTRADED_LIKE_CPP;

/// Validated trade-window spell ready to execute after the exchange commits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TradeSpellPlanLikeCpp {
    pub spell_id: u32,
    pub caster_guid: ObjectGuid,
    pub target_owner_guid: ObjectGuid,
    pub target_item_guid: ObjectGuid,
    pub cast_item_guid: Option<ObjectGuid>,
    pub enchant_slot: Option<EnchantmentSlot>,
    pub enchant_id: i32,
    pub enchant_duration_ms: u32,
}

/// Outcome of C++ `TradeHandler.cpp:358-427` pre-check and `Spell::CheckCast(true)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TradeSpellRejectLikeCpp {
    /// Missing `SpellInfo`, missing partner `TRADE_SLOT_NONTRADED` item, or
    /// missing `GetSpellCastItem` (`TradeHandler.cpp:364, 398`): clears accept
    /// mode and resets spell to 0 without `SMSG_CAST_FAILED`.
    PreCheckFailed,
    /// `Spell::CheckCast(true)` returned `res != SPELL_CAST_OK`
    /// (`TradeHandler.cpp:378-389, 413-426`): sends `SMSG_CAST_FAILED(res)` to
    /// the casting side, clears accept mode, and resets spell to 0.
    CheckCastFailed(SpellCastResult),
}

/// Validate one side's proposed trade spell (`TradeHandler.cpp:358-427`).
pub(crate) fn validate_trade_spell_at_accept_like_cpp(
    caster: &Player,
    partner: &Player,
    difficulty_id: u8,
    spell_store: Option<&SpellStore>,
    difficulties: Option<&DifficultyStore>,
    item_stats_store: Option<&ItemStatsStore>,
) -> Result<Option<TradeSpellPlanLikeCpp>, TradeSpellRejectLikeCpp> {
    let Some(caster_trade) = caster.trade_state_snapshot_like_cpp() else {
        return Ok(None);
    };
    let spell_id = caster_trade.spell_id;
    if spell_id == 0 {
        return Ok(None);
    }

    let Some(spell_info) = spell_store.and_then(|store| store.get(spell_id as i32)) else {
        return Err(TradeSpellRejectLikeCpp::PreCheckFailed);
    };

    // Resolve `TARGET_FLAG_TRADE_ITEM` via `partner->GetTradeData()->GetItem(TRADE_SLOT_NONTRADED)`.
    let target_item_guid = partner
        .trade_state_snapshot_like_cpp()
        .and_then(|trade| trade.items[usize::from(TRADE_SLOT_NONTRADED_LIKE_CPP)]);
    let Some(target_item_guid) = target_item_guid else {
        return Err(TradeSpellRejectLikeCpp::PreCheckFailed);
    };
    let Some(target_item) = partner.trade_item_by_guid_like_cpp(target_item_guid) else {
        return Err(TradeSpellRejectLikeCpp::PreCheckFailed);
    };

    let cast_item_guid = caster_trade.spell_cast_item_guid;
    let cast_item = match cast_item_guid {
        Some(guid) => {
            let Some(item) = caster.trade_item_by_guid_like_cpp(guid) else {
                return Err(TradeSpellRejectLikeCpp::PreCheckFailed);
            };
            Some(item)
        }
        None => None,
    };

    // C++ `Spell::CheckCast(true)` checks.
    if !caster.unit().is_alive() {
        return Err(TradeSpellRejectLikeCpp::CheckCastFailed(
            SpellCastResult::CasterDead,
        ));
    }

    let attrs = spell_store
        .and_then(|store| {
            store.misc_attributes_for_difficulty_like_cpp(
                spell_id as i32,
                difficulty_id,
                difficulties,
            )
        })
        .unwrap_or([0; 15]);
    let prevention_type = spell_store
        .and_then(|store| {
            store
                .prevention_type_at_difficulty_like_cpp(spell_id, difficulty_id, difficulties)
                .ok()
        })
        .unwrap_or(0);
    let school_mask = spell_store
        .and_then(|store| {
            store
                .hit_metadata_for_difficulty_like_cpp(spell_id as i32, difficulty_id, difficulties)
                .map(|meta| u32::from(meta.school_mask))
        })
        .unwrap_or(0);

    let unit_flags = caster.unit().unit_flags_like_cpp();
    if unit_flags.contains(UnitFlags::STUNNED)
        && attrs[5] & attributes::SPELL_ATTR5_ALLOW_WHILE_STUNNED == 0
    {
        return Err(TradeSpellRejectLikeCpp::CheckCastFailed(
            SpellCastResult::Stunned,
        ));
    }
    if unit_flags.contains(UnitFlags::CONFUSED)
        && attrs[5] & attributes::SPELL_ATTR5_ALLOW_WHILE_CONFUSED == 0
    {
        return Err(TradeSpellRejectLikeCpp::CheckCastFailed(
            SpellCastResult::Confused,
        ));
    }
    if unit_flags.contains(UnitFlags::FLEEING)
        && attrs[5] & attributes::SPELL_ATTR5_ALLOW_WHILE_FLEEING == 0
    {
        return Err(TradeSpellRejectLikeCpp::CheckCastFailed(
            SpellCastResult::Fleeing,
        ));
    }
    if unit_flags.contains(UnitFlags::SILENCED) && prevention_type & 1 != 0 {
        return Err(TradeSpellRejectLikeCpp::CheckCastFailed(
            SpellCastResult::Silenced,
        ));
    }
    if unit_flags.contains(UnitFlags::PACIFIED) && prevention_type & 2 != 0 {
        return Err(TradeSpellRejectLikeCpp::CheckCastFailed(
            SpellCastResult::Pacified,
        ));
    }

    let check_school_lock = school_mask != 0
        && (prevention_type & 1 != 0 || (prevention_type == 0 && (school_mask & !1) != 0));
    if check_school_lock
        && caster
            .unit()
            .subsystems()
            .spells
            .history
            .is_school_locked(
                school_mask,
                wow_world_core::session::unix_now_ms_like_cpp(),
            )
    {
        return Err(TradeSpellRejectLikeCpp::CheckCastFailed(
            SpellCastResult::NotReady,
        ));
    }

    if cast_item.is_none() {
        let known = caster
            .spell_runtime_like_cpp()
            .known_spells_like_cpp()
            .contains(&(spell_id as i32));
        if !known {
            return Err(TradeSpellRejectLikeCpp::CheckCastFailed(
                SpellCastResult::NotKnown,
            ));
        }
    } else if let Some(item) = cast_item
        && item.update_state() == ItemUpdateState::Removed
    {
        return Err(TradeSpellRejectLikeCpp::CheckCastFailed(
            SpellCastResult::ItemGone,
        ));
    }

    if target_item.update_state() == ItemUpdateState::Removed {
        return Err(TradeSpellRejectLikeCpp::CheckCastFailed(
            SpellCastResult::BadTargets,
        ));
    }

    let (enchant_slot, enchant_id, enchant_duration_ms) = extract_enchant_effect(spell_info)?;

    // C++ `Spell::CheckCast` (`Spell.cpp:7473-7478`): cannot enchant a vellum owned by another player
    // (`TRADE_SLOT_NONTRADED` always belongs to the trade partner).
    if enchant_slot == Some(EnchantmentSlot::EnhancementPermanent)
        && item_stats_store
            .and_then(|store| store.sparse_template(target_item.object().entry()))
            .is_some_and(|tpl| tpl.is_vellum_like_cpp())
    {
        return Err(TradeSpellRejectLikeCpp::CheckCastFailed(
            SpellCastResult::NotTradeable,
        ));
    }

    Ok(Some(TradeSpellPlanLikeCpp {
        spell_id,
        caster_guid: caster.guid(),
        target_owner_guid: partner.guid(),
        target_item_guid,
        cast_item_guid,
        enchant_slot,
        enchant_id,
        enchant_duration_ms,
    }))
}

fn extract_enchant_effect(
    spell_info: &wow_data::SpellInfo,
) -> Result<(Option<EnchantmentSlot>, i32, u32), TradeSpellRejectLikeCpp> {
    for eff in spell_info.effects() {
        match eff.effect {
            spell_effect_types::SPELL_EFFECT_ENCHANT_ITEM => {
                if eff.effect_misc_value_1 <= 0 {
                    return Err(TradeSpellRejectLikeCpp::CheckCastFailed(
                        SpellCastResult::BadTargets,
                    ));
                }
                return Ok((
                    Some(EnchantmentSlot::EnhancementPermanent),
                    eff.effect_misc_value_1,
                    0,
                ));
            }
            spell_effect_types::SPELL_EFFECT_ENCHANT_ITEM_TEMPORARY => {
                if eff.effect_misc_value_1 <= 0 {
                    return Err(TradeSpellRejectLikeCpp::CheckCastFailed(
                        SpellCastResult::BadTargets,
                    ));
                }
                let duration_ms = u32::try_from(eff.effect_base_points.max(0))
                    .unwrap_or(0)
                    .saturating_mul(1000);
                return Ok((
                    Some(EnchantmentSlot::EnhancementTemporary),
                    eff.effect_misc_value_1,
                    duration_ms,
                ));
            }
            spell_effect_types::SPELL_EFFECT_ENCHANT_ITEM_PRISMATIC => {
                if eff.effect_misc_value_1 <= 0 {
                    return Err(TradeSpellRejectLikeCpp::CheckCastFailed(
                        SpellCastResult::BadTargets,
                    ));
                }
                return Ok((
                    Some(EnchantmentSlot::EnhancementSocketPrismatic),
                    eff.effect_misc_value_1,
                    0,
                ));
            }
            _ => {}
        }
    }
    Ok((None, 0, 0))
}

/// Build `SMSG_CAST_FAILED` for a failed trade-spell `CheckCast`.
pub(crate) fn trade_spell_cast_failed_bytes(spell_id: u32, reason: SpellCastResult) -> Vec<u8> {
    CastFailed {
        cast_id: ObjectGuid::EMPTY,
        spell_id: spell_id as i32,
        visual: SpellCastVisual::default(),
        reason: reason as i32,
        fail_arg1: 0,
        fail_arg2: 0,
    }
    .to_bytes()
}

/// Apply the enchantment half of a committed trade spell to the partner's
/// `TRADE_SLOT_NONTRADED` item (`SpellEffects.cpp:2346-2526`).
///
/// Returns `(target_item_entry_id, optional_item_values_update_packet)`.
pub(crate) fn apply_trade_spell_target_owner_like_cpp(
    target_owner: &mut Player,
    plan: &TradeSpellPlanLikeCpp,
) -> (i32, Option<Vec<u8>>) {
    let target_map_id = target_owner.unit().world().map_id() as u16;
    let Some(target_item) = target_owner
        .inventory_runtime_mut_like_cpp()
        .item_objects_mut()
        .get_mut(&plan.target_item_guid)
    else {
        return (0, None);
    };
    let target_item_id = target_item.object().entry() as i32;
    let update_packet = if let Some(slot) = plan.enchant_slot {
        target_item.set_enchantment(slot, plan.enchant_id, plan.enchant_duration_ms, 0);
        let cleared_tradeable = slot == EnchantmentSlot::EnhancementPermanent
            && target_item.clear_soulbound_tradeable();
        let dynamic_flags = cleared_tradeable.then_some(target_item.data().dynamic_flags);
        Some(
            UpdateObject::item_enchantment_update(
                plan.target_item_guid,
                target_map_id,
                slot as usize,
                plan.enchant_id,
                plan.enchant_duration_ms,
                0,
                dynamic_flags,
            )
            .to_bytes(),
        )
    } else {
        None
    };
    (target_item_id, update_packet)
}

/// Consume 1 count of `GetSpellCastItem` on the caster when set, and read
/// `(map_id, instance_id)` for the `HighGuid::Cast` cast ID.
pub(crate) fn apply_trade_spell_caster_like_cpp(
    caster: &mut Player,
    plan: &TradeSpellPlanLikeCpp,
) -> (
    u32,
    u32,
    Option<(ObjectGuid, u8, u8)>,
    Option<(ObjectGuid, u32)>,
) {
    let map_id = caster.unit().world().map_id();
    let instance_id = caster.unit().world().instance_id();
    let mut consumed_item_removed = None;
    let mut consumed_item_stack_update = None;
    if let Some(cast_guid) = plan.cast_item_guid {
        let count = caster
            .trade_item_by_guid_like_cpp(cast_guid)
            .map(|item| item.count());
        if let Some(count) = count {
            if count > 1 {
                let new_count = count - 1;
                if caster.trade_set_stack_count_like_cpp(cast_guid, new_count) {
                    consumed_item_stack_update = Some((cast_guid, new_count));
                }
            } else if let Some(TradeTakenItemLikeCpp {
                item, bag, slot, ..
            }) = caster.trade_take_item_like_cpp(cast_guid)
            {
                consumed_item_removed = Some((item.object().guid(), bag, slot));
            }
        }
    }
    (
        map_id,
        instance_id,
        consumed_item_removed,
        consumed_item_stack_update,
    )
}

/// Build the `(caster_packets, target_owner_packets)` emitted after a trade
/// spell executes (`SMSG_UPDATE_OBJECT` enchantment delta, `SMSG_SPELL_GO`
/// with `TARGET_FLAG_TRADE_ITEM`, and `SMSG_ENCHANTMENT_LOG`).
pub(crate) fn build_trade_spell_packets_like_cpp(
    plan: &TradeSpellPlanLikeCpp,
    target_item_id: i32,
    map_id: u32,
    instance_id: u32,
    target_item_update: Option<Vec<u8>>,
) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
    let cast_id = ObjectGuid::create_world_object(
        HighGuid::Cast,
        0,
        1,
        map_id as u16,
        instance_id,
        plan.spell_id,
        1,
    );
    let spell_go = SpellGoPkt {
        caster: plan.caster_guid,
        cast_id,
        original_cast_id: cast_id,
        spell_id: plan.spell_id as i32,
        visual: SpellCastVisual::default(),
        cast_flags: 0x0000_0002,
        cast_flags_ex: 0,
        cast_time_ms: 0,
        target: SpellTargetData::trade_item(plan.target_item_guid),
        cast_data: SpellCastData::default(),
        hit_targets: Vec::new(),
        miss_targets: Vec::new(),
    }
    .to_bytes();

    let mut caster_packets = vec![spell_go.clone()];
    let mut target_owner_packets = Vec::with_capacity(3);
    if let Some(update_pkt) = target_item_update {
        target_owner_packets.push(update_pkt);
    }
    target_owner_packets.push(spell_go);

    if let Some(slot) = plan.enchant_slot {
        let log = EnchantmentLog {
            owner: plan.target_owner_guid,
            caster: plan.caster_guid,
            item_guid: plan.target_item_guid,
            item_id: target_item_id,
            enchantment: plan.enchant_id,
            enchant_slot: slot as i32,
        }
        .to_bytes();
        caster_packets.push(log.clone());
        target_owner_packets.push(log);
    }

    (caster_packets, target_owner_packets)
}
