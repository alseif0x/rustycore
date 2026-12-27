// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.200 weapon enchantment & item-on-proc combat spell dispatch
//! (`Player::CastItemCombatSpell`, `Player.cpp:8265-8431`, `Unit.cpp:7801-7824`).
//!
//! ## Intentional Departure Contract (AGENTS.md Rule 4)
//! In `woltk-trinity-legacy` (`Player.cpp:8402-8428`), an upstream merge left two
//! back-to-back `if (roll_chance_f(chance))` blocks for the same enchantment slot
//! (first without `ENCHANT_PROC_ATTR_LIMIT_60`, second with `ENCHANT_PROC_ATTR_LIMIT_60`).
//! RustyCore intentionally executes a **single** `roll_chance_f(chance)` per combat
//! enchantment effect with `ENCHANT_PROC_ATTR_LIMIT_60` scaling applied, matching
//! retail WotLK 3.4.3 single-proc behavior and avoiding duplicate double-procs.

use wow_constants::SpellModOp;
use wow_constants::item::EnchantmentSlot;
use wow_core::ObjectGuid;
use wow_data::spell::{
    PROC_FLAG_DEAL_MELEE_ABILITY_LIKE_CPP, PROC_FLAG_DEAL_MELEE_SWING_LIKE_CPP,
    PROC_FLAG_MAIN_HAND_WEAPON_SWING_LIKE_CPP, PROC_FLAG_OFF_HAND_WEAPON_SWING_LIKE_CPP,
    PROC_HIT_ABSORB_LIKE_CPP, PROC_HIT_CRITICAL_LIKE_CPP, PROC_HIT_NORMAL_LIKE_CPP,
};
use wow_entities::{EQUIPMENT_SLOT_MAINHAND, EQUIPMENT_SLOT_OFFHAND, INVENTORY_SLOT_BAG_0};

use crate::effect_session::apply_player_spell_mod_like_cpp;
use crate::execution_session::SpellExecutionHostLikeCpp;

use super::ProcEventRuntimeInfoLikeCpp;

/// C++ `ITEM_ENCHANTMENT_TYPE_COMBAT_SPELL` (`DBCEnums.h`).
const ITEM_ENCHANTMENT_TYPE_COMBAT_SPELL_LIKE_CPP: u8 = 1;
/// C++ `ITEM_SPELLTRIGGER_ON_PROC` (`ItemTemplate.h`).
const ITEM_SPELLTRIGGER_ON_PROC_LIKE_CPP: i8 = 2;
/// C++ `ENCHANT_PROC_ATTR_WHITE_HIT` (`SpellMgr.h`).
pub const ENCHANT_PROC_ATTR_WHITE_HIT_LIKE_CPP: u32 = 0x0000_0001;
/// C++ `ENCHANT_PROC_ATTR_LIMIT_60` (`SpellMgr.h`).
pub const ENCHANT_PROC_ATTR_LIMIT_60_LIKE_CPP: u32 = 0x0000_0002;
/// C++ Rogue Shiv spell ID (`Player.cpp:8399`).
pub const SPELL_ROGUE_SHIV_LIKE_CPP: i32 = 5_938;
/// C++ `ITEM_FLAG_LEGACY` (`ItemDefines.h`).
const ITEM_FLAG_LEGACY_LIKE_CPP: u32 = 0x0020_0000;

/// Planned weapon combat-enchant or item-on-proc cast executed outside entity locks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PlannedWeaponEnchantProcLikeCpp {
    pub spell_id: i32,
    pub target_guid: ObjectGuid,
    pub base_points_override: Option<i32>,
}

/// C++ `Unit::GetWeaponProcChance` (`Unit.cpp:7801-7810`):
/// MH `base_attack_time * 1.8 / 1000.0`, OH `base_attack_time * 1.6 / 1000.0`.
#[must_use]
pub fn weapon_proc_chance_like_cpp(attack_speed_ms: u32, is_offhand: bool) -> f32 {
    if attack_speed_ms == 0 {
        return 0.0;
    }
    let factor = if is_offhand { 1.6_f32 } else { 1.8_f32 };
    (attack_speed_ms as f32) * factor / 1000.0
}

/// C++ `Unit::GetPPMProcChance(WeaponSpeed, PPM, spellProto)` (`Unit.cpp:7812-7824`):
/// applies `SpellModOp::ProcFrequency` (`26`) to `ppm`, then returns
/// `floor(weapon_speed_ms * effective_ppm / 600.0)`.
#[must_use]
pub fn ppm_proc_chance_with_mod_like_cpp(weapon_speed_ms: u32, effective_ppm: f32) -> f32 {
    if weapon_speed_ms == 0 || effective_ppm <= 0.0 {
        return 0.0;
    }
    ((weapon_speed_ms as f32) * effective_ppm / 600.0).floor()
}

/// C++ `ENCHANT_PROC_ATTR_LIMIT_60` (`Player.cpp:8416-8426`):
/// reduces effect base points by `4%` per level above 60 (`max(0, 100 - 4 * (lvl - 60))`).
#[must_use]
pub fn scale_limit_60_effect_value_like_cpp(base_value: i32, target_level: u8) -> i32 {
    if target_level <= 60 {
        return base_value;
    }
    let lvl_diff = i32::from(target_level - 60);
    let effect_pct = (100 - lvl_diff.saturating_mul(4)).max(0);
    (i64::from(base_value) * i64::from(effect_pct) / 100) as i32
}

struct EquippedWeaponSnapshot {
    item_entry: u32,
    is_broken: bool,
    enchantments: Vec<(EnchantmentSlot, u32)>,
    mh_speed_ms: u32,
    oh_speed_ms: u32,
    player_level: u8,
}

/// Collect weapon-enchant combat procs and `ITEM_SPELLTRIGGER_ON_PROC` item spells
/// (`Player::CastItemCombatSpell`, `Player.cpp:8265-8431`).
pub(super) fn collect_weapon_enchant_procs_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    event: &ProcEventRuntimeInfoLikeCpp,
    roll: &mut dyn FnMut(f32) -> bool,
) -> Vec<PlannedWeaponEnchantProcLikeCpp> {
    let melee_eligible = (event.type_mask_actor[0]
        & (PROC_FLAG_DEAL_MELEE_SWING_LIKE_CPP
            | PROC_FLAG_MAIN_HAND_WEAPON_SWING_LIKE_CPP
            | PROC_FLAG_OFF_HAND_WEAPON_SWING_LIKE_CPP
            | PROC_FLAG_DEAL_MELEE_ABILITY_LIKE_CPP))
        != 0;
    if !melee_eligible || event.action_target_guid.is_empty() {
        return Vec::new();
    }
    let Some(player_guid) = host.player_guid() else {
        return Vec::new();
    };
    if event.actor_guid != player_guid {
        return Vec::new();
    }

    let equip_slot = if event.is_offhand_attack {
        EQUIPMENT_SLOT_OFFHAND
    } else {
        EQUIPMENT_SLOT_MAINHAND
    };

    let Some(weapon) = host
        .core()
        .with_owned_player_like_cpp(|player| {
            let inv_rt = player.inventory_runtime_like_cpp();
            let item_guid = player
                .get_item_by_pos(INVENTORY_SLOT_BAG_0, equip_slot)
                .or_else(|| inv_rt.inventory_items().get(&equip_slot).map(|i| i.guid))?;
            let item = inv_rt.item_objects().get(&item_guid)?;
            let speeds = player.unit().base_attack_speed();
            let enchantments: Vec<(EnchantmentSlot, u32)> = item
                .data()
                .enchantments
                .iter()
                .enumerate()
                .filter_map(|(idx, e)| {
                    let id = u32::try_from(e.id).ok().filter(|&id| id > 0)?;
                    let slot = <EnchantmentSlot as num_traits::FromPrimitive>::from_usize(idx)?;
                    Some((slot, id))
                })
                .collect();
            Some(EquippedWeaponSnapshot {
                item_entry: item.object().entry(),
                is_broken: item.is_broken(),
                enchantments,
                mh_speed_ms: speeds[0],
                oh_speed_ms: speeds[1],
                player_level: player.unit().data().level.clamp(1, i32::from(u8::MAX)) as u8,
            })
        })
        .flatten()
    else {
        return Vec::new();
    };

    // C++ `Player.cpp:8267`: broken weapons cannot proc combat spells or enchants.
    if weapon.is_broken {
        return Vec::new();
    }

    let hand_speed_ms = if event.is_offhand_attack {
        event.weapon_speed_ms.unwrap_or(weapon.oh_speed_ms)
    } else {
        event.weapon_speed_ms.unwrap_or(weapon.mh_speed_ms)
    };
    let can_trigger = (event.hit_mask
        & (PROC_HIT_NORMAL_LIKE_CPP | PROC_HIT_CRITICAL_LIKE_CPP | PROC_HIT_ABSORB_LIKE_CPP))
        != 0;
    let is_yellow_ability = event.triggering_spell_id.is_some();
    let is_shiv = event.triggering_spell_id == Some(SPELL_ROGUE_SHIV_LIKE_CPP);

    let hub = host.hub_ref();
    let item_stats_store = hub.catalogs.items.stats_store.as_deref();
    let proto_delay_ms = item_stats_store
        .and_then(|store| store.weapon_template(weapon.item_entry))
        .map(|w| u32::from(w.item_delay))
        .filter(|&d| d > 0)
        .unwrap_or(hand_speed_ms);
    let spell_store = hub.catalogs.spell_store().map(AsRef::as_ref);
    let aura_options_store = hub
        .catalogs
        .spell_catalogs
        .spell_aura_options_store
        .as_deref();

    let mut triggered = Vec::new();

    // 1) Item `ITEM_SPELLTRIGGER_ON_PROC` effects (`Player.cpp:8311-8343`).
    let is_legacy_item = item_stats_store
        .and_then(|store| store.raw_flags(weapon.item_entry))
        .is_some_and(|flags| (flags[0] & ITEM_FLAG_LEGACY_LIKE_CPP) != 0);
    if can_trigger
        && !is_legacy_item
        && let Some(item_effects) = hub
            .catalogs
            .items
            .effect_store
            .as_deref()
            .map(|store| store.item_effects_for_item_id_like_cpp(weapon.item_entry))
    {
        for eff in item_effects {
            if eff.trigger_type != ITEM_SPELLTRIGGER_ON_PROC_LIKE_CPP || eff.spell_id <= 0 {
                continue;
            }
            let Some(spell_info) = spell_store.and_then(|s| s.get(eff.spell_id)) else {
                continue;
            };
            let mut chance = u32::try_from(eff.spell_id)
                .ok()
                .and_then(|sid| aura_options_store?.entry_for_spell_difficulty_like_cpp(sid, 0))
                .map_or(0.0_f32, |opt| f32::from(opt.proc_chance));
            if chance > 100.0 || chance <= 0.0 {
                chance = weapon_proc_chance_like_cpp(hand_speed_ms, event.is_offhand_attack);
            }
            if chance > 0.0 && roll(chance) {
                let target_guid = if wow_data::represented_spell_is_positive_like_cpp(spell_info) {
                    player_guid
                } else {
                    event.action_target_guid
                };
                triggered.push(PlannedWeaponEnchantProcLikeCpp {
                    spell_id: eff.spell_id,
                    target_guid,
                    base_points_override: None,
                });
            }
        }
    }

    // 2) Weapon combat enchantments (`Player.cpp:8345-8430`, single-roll contract).
    let Some(ench_store) = hub
        .catalogs
        .spell_catalogs
        .spell_item_enchantment_store
        .as_deref()
    else {
        return triggered;
    };

    let victim_level = if event.action_target_guid == player_guid {
        weapon.player_level
    } else {
        host.core()
            .read_world_creature_like_cpp(event.action_target_guid, |c| {
                c.unit().data().level.clamp(1, i32::from(u8::MAX)) as u8
            })
            .unwrap_or(weapon.player_level)
    };

    for (e_slot, enchant_id) in weapon.enchantments {
        let Some(ench) = ench_store.get(enchant_id) else {
            continue;
        };
        let proc_override = hub.catalogs.spell_enchant_proc_event_like_cpp(enchant_id);
        for idx in 0..3 {
            if ench.effect[idx] != ITEM_ENCHANTMENT_TYPE_COMBAT_SPELL_LIKE_CPP {
                continue;
            }
            // HitMask gate (`Player.cpp:8359-8371`).
            if let Some(ov) = proc_override
                && ov.hit_mask != 0
            {
                if (ov.hit_mask & event.hit_mask) == 0 {
                    continue;
                }
            } else if !can_trigger {
                continue;
            }
            // White-hit only gate (`Player.cpp:8374`).
            if let Some(ov) = proc_override
                && (ov.attributes_mask & ENCHANT_PROC_ATTR_WHITE_HIT_LIKE_CPP) != 0
                && is_yellow_ability
            {
                continue;
            }
            let spell_id = ench.effect_arg[idx] as i32;
            if spell_id <= 0 {
                continue;
            }
            let Some(spell_info) = spell_store.and_then(|s| s.get(spell_id)) else {
                continue;
            };

            let mut chance = if ench.effect_points_min[idx] != 0 {
                f32::from(ench.effect_points_min[idx].max(0) as u16)
            } else {
                weapon_proc_chance_like_cpp(hand_speed_ms, event.is_offhand_attack)
            };
            if let Some(ov) = proc_override {
                if ov.procs_per_minute > 0.0 {
                    let effective_ppm = apply_player_spell_mod_like_cpp(
                        host,
                        spell_id,
                        SpellModOp::ProcFrequency,
                        ov.procs_per_minute,
                    );
                    chance = ppm_proc_chance_with_mod_like_cpp(proto_delay_ms, effective_ppm);
                } else if ov.chance > 0.0 {
                    chance = ov.chance;
                }
            }

            // C++ `Player.cpp:8396`: apply `SpellModOp::ProcChance` (`18`).
            chance =
                apply_player_spell_mod_like_cpp(host, spell_id, SpellModOp::ProcChance, chance);

            // C++ `Player.cpp:8399-8400`: Shiv (5938) forces 100% temp-enchant poison proc.
            if is_shiv && e_slot == EnchantmentSlot::EnhancementTemporary {
                chance = 100.0;
            }

            if chance > 0.0 && roll(chance) {
                let is_positive = wow_data::represented_spell_is_positive_like_cpp(spell_info);
                let target_guid = if is_positive {
                    player_guid
                } else {
                    event.action_target_guid
                };
                let target_level = if is_positive {
                    weapon.player_level
                } else {
                    victim_level
                };
                let base_points_override = if proc_override.is_some_and(|ov| {
                    (ov.attributes_mask & ENCHANT_PROC_ATTR_LIMIT_60_LIKE_CPP) != 0
                }) && target_level > 60
                {
                    let base = spell_info
                        .effects()
                        .first()
                        .map_or(spell_info.effect_base_points, |eff| {
                            eff.calc_value_no_caster_like_cpp()
                        });
                    Some(scale_limit_60_effect_value_like_cpp(base, target_level))
                } else {
                    None
                };

                triggered.push(PlannedWeaponEnchantProcLikeCpp {
                    spell_id,
                    target_guid,
                    base_points_override,
                });
            }
        }
    }

    triggered
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weapon_proc_chance_ppm_and_limit_60_scaling_match_cpp() {
        assert!((weapon_proc_chance_like_cpp(2_600, false) - 4.68).abs() < 1e-4);
        assert!((weapon_proc_chance_like_cpp(1_500, true) - 2.4).abs() < 1e-4);
        assert_eq!(weapon_proc_chance_like_cpp(0, false), 0.0);

        // floor(2600 * 1.0 / 600.0) = floor(4.333) = 4.0
        assert_eq!(ppm_proc_chance_with_mod_like_cpp(2_600, 1.0), 4.0);
        // floor(1500 * 6.0 / 600.0) = 15.0
        assert_eq!(ppm_proc_chance_with_mod_like_cpp(1_500, 6.0), 15.0);

        // ENCHANT_PROC_ATTR_LIMIT_60: 4% reduction per level above 60
        assert_eq!(scale_limit_60_effect_value_like_cpp(100, 60), 100);
        assert_eq!(scale_limit_60_effect_value_like_cpp(100, 70), 60);
        assert_eq!(scale_limit_60_effect_value_like_cpp(100, 80), 20);
        assert_eq!(scale_limit_60_effect_value_like_cpp(100, 85), 0);
    }
}
