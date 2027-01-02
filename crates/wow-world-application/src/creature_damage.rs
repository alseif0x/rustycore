// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! The creature spell damage with its kill cascade (#1363 slice 12b2b),
//! moved from the World
//! `session/spell_effects/effect_combat/damage_and_combat_application.rs`.
//! It is orchestration above loot-ops, quest and the XP grant: C++
//! `Unit::DealDamage` → `Unit::Kill` → loot, `Player::GiveXP`, reputation and
//! `KilledMonsterCredit`, in that order. The spell crate's
//! `SpellEffectHostLikeCpp::apply_damage_from_caster_like_cpp` stays the
//! entry point; the World implements it with this function.

use tracing::{debug, info};
use wow_core::ObjectGuid;
use wow_world_entities::WorldEntitiesHostLikeCpp;
use wow_world_loot_ops::LootSessionHostLikeCpp;
use wow_world_spell::SpellEffectHostLikeCpp;

/// The World operation the kill cascade calls beyond its hosts.
pub trait CreatureDamageHostLikeCpp:
    SpellEffectHostLikeCpp
    + LootSessionHostLikeCpp
    + crate::TrainerSessionHostLikeCpp
    + wow_world_inventory::VendorSessionHostLikeCpp
    + Send
    + Sync
{
    /// C++ `Player::GetGroup()` members other than the player, for tap rights.
    fn current_group_member_guids_for_tap_like_cpp(
        &self,
        player_guid: ObjectGuid,
    ) -> Vec<ObjectGuid>;
}

pub async fn apply_damage_from_caster_like_cpp<H: CreatureDamageHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    spell_id: Option<i32>,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    damage_amount: u32,
    // C++ `SpellNonMeleeDamage::castId`/`SpellVisual`: the combat log needs
    // the cast identity the client correlates with `SMSG_SPELL_GO`. Callers
    // without a represented cast context pass an empty GUID and no visual.
    cast_id: ObjectGuid,
    spell_visual_id: u32,
) -> Result<(), &'static str> {
    use wow_packet::ServerPacket;
    use wow_packet::packets::movement::MonsterMoveStop;

    let player_guid = host.player_guid().ok_or("No player GUID")?;
    let account_id = host.core().account_id;
    let caster_is_session_player = caster_guid == player_guid;
    let controlling_player_guid = if caster_guid.is_player() {
        Some(caster_guid)
    } else {
        host.core_mut()
            .mutate_world_creature(caster_guid, |creature| {
                creature
                    .unit()
                    .subsystems()
                    .control
                    .charmer_or_owner_guid()
                    .filter(|guid| guid.is_player())
            })
            .flatten()
    };
    let caster_rewards_session_player = controlling_player_guid == Some(player_guid);
    let tap_group_guids = caster_rewards_session_player
        .then(|| host.current_group_member_guids_for_tap_like_cpp(player_guid))
        .unwrap_or_default();
    let difficulty = host.core().current_map_difficulty_id_like_cpp();
    let difficulty_store = host.hub_ref().catalogs.difficulty_store().cloned();
    let suppress_harmful_threat = spell_id.is_some_and(|spell_id| {
        host.hub_ref().catalogs.spell_store().is_some_and(|store| {
            store.has_attribute_for_difficulty_like_cpp(
                spell_id,
                difficulty,
                difficulty_store.as_deref(),
                1,
                wow_data::spell::attributes::SPELL_ATTR1_NO_THREAT,
            ) || store.has_attribute_for_difficulty_like_cpp(
                spell_id,
                difficulty,
                difficulty_store.as_deref(),
                4,
                wow_data::spell::attributes::SPELL_ATTR4_NO_HARMFUL_THREAT,
            )
        })
    });
    let no_initial_threat = spell_id.is_some_and(|spell_id| {
        host.hub_ref().catalogs.spell_store().is_some_and(|store| {
            store.has_attribute_for_difficulty_like_cpp(
                spell_id,
                difficulty,
                difficulty_store.as_deref(),
                2,
                wow_data::spell::attributes::SPELL_ATTR2_NO_INITIAL_THREAT,
            )
        })
    });
    let spell_threat_entry = spell_id
        .and_then(|spell_id| u32::try_from(spell_id).ok())
        .and_then(|spell_id| {
            host.hub_ref()
                .catalogs
                .spell_threat_entry_like_cpp(spell_id)
        })
        .copied();
    let spell_threat_pct_mod = spell_threat_entry.map_or(1.0, |entry| entry.pct_mod);
    let spell_school_mask = spell_id
        .and_then(|spell_id| u32::try_from(spell_id).ok())
        .map_or(1, |spell_id| {
            host.hub_ref()
                .catalogs
                .spell_school_mask_for_difficulty_like_cpp(
                    spell_id,
                    host.core().current_map_difficulty_id_like_cpp(),
                )
        });
    // C++ PvP spell damage + `Player::RewardHonor` honorable-kill path (`Player.cpp:6532-6661`).
    if target_guid.is_player() && target_guid != player_guid {
        return crate::pvp_kill_reward::apply_pvp_spell_damage_and_honor_like_cpp(
            host,
            spell_id,
            caster_guid,
            target_guid,
            damage_amount,
            spell_school_mask,
            cast_id,
            spell_visual_id,
            &tap_group_guids,
        );
    }
    let caster_school_threat_mod = if caster_is_session_player {
        wow_world_spell::hydrate_canonical_threat_relevant_auras_like_cpp(host);
        host.core()
            .mutate_canonical_player_like_cpp(|player| {
                player
                    .unit()
                    .subsystems()
                    .auras
                    .total_aura_multiplier_by_misc_mask_like_cpp(
                        wow_data::spell::aura_types::SPELL_AURA_MOD_THREAT,
                        spell_school_mask,
                    )
            })
            .unwrap_or(1.0)
    } else {
        1.0
    };

    // C++ `Unit::CalculateSpellDamageTaken` (`Unit.cpp:1140-1215`, `Unit.cpp:1688-1787`,
    // `Unit.cpp:7041-7069`, D-H3): resolve spell critical strike bonus and non-physical
    // school resistance modifiers for represented player spell casts.
    let cant_crit = spell_id.is_some_and(|spell_id| {
        host.hub_ref().catalogs.spell_store().is_some_and(|store| {
            store.has_attribute_for_difficulty_like_cpp(
                spell_id,
                difficulty,
                difficulty_store.as_deref(),
                2,
                wow_data::spell::attributes::SPELL_ATTR2_CANT_CRIT,
            )
        })
    });
    let pierces_school_immunity = spell_id.is_some_and(|spell_id| {
        host.hub_ref().catalogs.spell_store().is_some_and(|store| {
            store.has_attribute_for_difficulty_like_cpp(
                spell_id,
                difficulty,
                difficulty_store.as_deref(),
                0,
                wow_data::spell::attributes::SPELL_ATTR0_NO_IMMUNITIES,
            ) || store.has_attribute_for_difficulty_like_cpp(
                spell_id,
                difficulty,
                difficulty_store.as_deref(),
                2,
                wow_data::spell::attributes::SPELL_ATTR2_NO_SCHOOL_IMMUNITIES,
            )
        })
    });
    let has_attr = |idx: usize, bit: u32| {
        spell_id.is_some_and(|sid| {
            host.hub_ref().catalogs.spell_store().is_some_and(|store| {
                store.has_attribute_for_difficulty_like_cpp(
                    sid,
                    difficulty,
                    difficulty_store.as_deref(),
                    idx,
                    bit,
                )
            })
        })
    };
    let always_hit = has_attr(3, wow_data::spell::attributes::SPELL_ATTR3_ALWAYS_HIT);
    let no_avoidance = has_attr(3, wow_data::spell::attributes::SPELL_ATTR3_NO_AVOIDANCE);
    let no_attack_miss = has_attr(7, wow_data::spell::attributes::SPELL_ATTR7_NO_ATTACK_MISS);
    let no_active_defense = has_attr(
        0,
        wow_data::spell::attributes::SPELL_ATTR0_NO_ACTIVE_DEFENSE,
    );
    let no_attack_dodge = has_attr(
        7,
        wow_world_spell::spell_crit_and_resist::SPELL_ATTR7_NO_ATTACK_DODGE_LIKE_CPP,
    );
    let no_attack_parry = has_attr(
        7,
        wow_world_spell::spell_crit_and_resist::SPELL_ATTR7_NO_ATTACK_PARRY_LIKE_CPP,
    );
    let no_attack_block = has_attr(
        8,
        wow_world_spell::spell_crit_and_resist::SPELL_ATTR8_NO_ATTACK_BLOCK_LIKE_CPP,
    );
    let unaffected_by_invulnerability =
        has_attr(0, wow_data::spell::attributes::SPELL_ATTR0_NO_IMMUNITIES);
    let ignore_damage_taken_modifiers = has_attr(
        4,
        wow_data::spell::attributes::SPELL_ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS,
    );
    // C++ `Unit.cpp:1012-1013` (`SPELL_ATTR3_NO_DURABILITY_LOSS = 0x0000_0020`):
    let spell_no_durability_loss = has_attr(3, 0x0000_0020);
    let spell_store_for_crit = host.hub_ref().catalogs.spell_store().cloned();
    let aura_options_for_reflect = host
        .hub_ref()
        .catalogs
        .spell_catalogs
        .spell_aura_options_store
        .clone();
    let difficulties_for_crit = host.hub_ref().catalogs.difficulty_store().cloned();
    let class_options_for_crit = host.hub_ref().catalogs.spell_class_options_store().cloned();
    let spell_is_aoe = spell_id.is_some_and(|sid| {
        wow_world_spell::spell_is_area_of_effect_like_cpp(
            spell_store_for_crit.as_deref(),
            sid,
            difficulty,
            difficulties_for_crit.as_deref(),
        )
    });
    let (caster_detaunted_by_target, caster_total_threat_mod) = if caster_is_session_player {
        host.core()
            .with_owned_player_like_cpp(|player| {
                let auras = &player.unit().subsystems().auras;
                (
                    wow_world_spell::victim_has_detaunt_from_caster_like_cpp(
                        auras,
                        spell_store_for_crit.as_deref(),
                        difficulties_for_crit.as_deref(),
                        target_guid,
                    ),
                    auras.total_aura_modifier_like_cpp(
                        wow_data::spell::aura_types::SPELL_AURA_MOD_TOTAL_THREAT,
                    ),
                )
            })
            .unwrap_or((false, 0))
    } else {
        (false, 0)
    };
    let spell_dmg_class = spell_id.and_then(|sid| {
        spell_store_for_crit.as_deref().and_then(|store| {
            store.spell_dmg_class_for_difficulty_like_cpp(
                sid,
                difficulty,
                difficulties_for_crit.as_deref(),
            )
        })
    });
    let spell_mechanic_mask = spell_id.map_or(0, |sid| {
        spell_store_for_crit.as_deref().map_or(0, |store| {
            store.spell_all_effects_mechanic_mask_for_difficulty_like_cpp(
                sid,
                difficulty,
                difficulties_for_crit.as_deref(),
            )
        })
    });
    let (
        caster_level,
        caster_crit_pct,
        caster_crit_damage_mult,
        caster_spell_penetration,
        caster_mod_target_resistance,
        caster_armor_penetration_pct,
        caster_mod_target_physical_resistance,
        caster_ignore_target_resist_normal_pct,
        caster_expertise_reduction_pct,
        caster_dodge_reduction_pct,
        caster_ignore_target_resist_effects,
        caster_crit_vs_health_auras,
        caster_mod_spell_hit_chance,
        caster_mod_melee_hit_chance,
        caster_mod_ranged_hit_chance,
        caster_mod_hit_aura,
    ) = if caster_is_session_player && spell_id.is_some() {
        let school_idx =
            wow_world_spell::spell_crit_and_resist::first_school_index_in_mask_like_cpp(
                spell_school_mask,
            );
        let stats = host
            .core()
            .canonical_player_effective_combat_stats_like_cpp()
            .unwrap_or_default();
        let (
            level,
            crit_mult,
            ignore_resist_effects,
            ignore_resist_normal_pct,
            dodge_red_pct,
            crit_vs_health,
            spell_hit_aura,
            hit_aura,
        ) = host
            .core()
            .mutate_canonical_player_like_cpp(|player| {
                let auras = &player.unit().subsystems().auras;
                let crit_mult = auras.total_aura_multiplier_by_misc_mask_like_cpp(
                    wow_data::spell::aura_types::SPELL_AURA_MOD_CRIT_DAMAGE_BONUS,
                    spell_school_mask,
                );
                let ignore_resist_effects =
                    wow_world_spell::collect_ignore_target_resist_amounts_like_cpp(
                        auras,
                        spell_store_for_crit.as_deref(),
                        difficulties_for_crit.as_deref(),
                        spell_school_mask,
                    );
                let ignore_resist_normal_pct =
                    wow_world_spell::collect_ignore_target_resist_amounts_like_cpp(
                        auras,
                        spell_store_for_crit.as_deref(),
                        difficulties_for_crit.as_deref(),
                        1,
                    )
                    .into_iter()
                    .fold(0_i32, i32::saturating_add) as f32;
                let dodge_red_pct = wow_world_spell::total_aura_modifier_including_runtime_like_cpp(
                    auras,
                    spell_store_for_crit.as_deref(),
                    difficulties_for_crit.as_deref(),
                    wow_data::spell::aura_types::SPELL_AURA_MOD_ENEMY_DODGE,
                    None,
                ) as f32;
                let crit_vs_health = spell_store_for_crit
                    .as_deref()
                    .map(|store| {
                        wow_world_spell::collect_crit_chance_versus_target_health_auras_like_cpp(
                            auras.runtime_applications_like_cpp(),
                            store,
                            difficulties_for_crit.as_deref(),
                        )
                    })
                    .unwrap_or_default();
                let spell_hit_aura =
                    wow_world_spell::total_aura_modifier_including_runtime_like_cpp(
                        auras,
                        spell_store_for_crit.as_deref(),
                        difficulties_for_crit.as_deref(),
                        wow_data::spell::aura_types::SPELL_AURA_MOD_SPELL_HIT_CHANCE,
                        None,
                    );
                let hit_aura = wow_world_spell::total_aura_modifier_including_runtime_like_cpp(
                    auras,
                    spell_store_for_crit.as_deref(),
                    difficulties_for_crit.as_deref(),
                    wow_data::spell::aura_types::SPELL_AURA_MOD_HIT_CHANCE,
                    None,
                );
                (
                    player.unit().data().level.clamp(0, i32::from(u8::MAX)) as u8,
                    crit_mult,
                    ignore_resist_effects,
                    ignore_resist_normal_pct,
                    dodge_red_pct,
                    crit_vs_health,
                    spell_hit_aura,
                    hit_aura,
                )
            })
            .unwrap_or((1, 1.0, Vec::new(), 0.0, 0.0, Vec::new(), 0, 0));
        let rating_bonus = |cr: u32| -> f32 {
            let rating = stats
                .combat_ratings
                .get(cr as usize)
                .copied()
                .unwrap_or(0)
                .max(0) as f32;
            if rating > 0.0 {
                rating
                    * host
                        .hub_ref()
                        .catalogs
                        .combat_rating_multiplier_like_cpp(level, cr)
            } else {
                0.0
            }
        };
        let mod_spell_hit =
            wow_world_spell::spell_crit_and_resist::PLAYER_BASE_MOD_SPELL_HIT_CHANCE_LIKE_CPP
                + spell_hit_aura as f32
                + rating_bonus(wow_world_spell::spell_crit_and_resist::CR_HIT_SPELL_LIKE_CPP);
        let mod_melee_hit =
            wow_world_spell::spell_crit_and_resist::PLAYER_BASE_MOD_MELEE_HIT_CHANCE_LIKE_CPP
                + rating_bonus(wow_world_spell::spell_crit_and_resist::CR_HIT_MELEE_LIKE_CPP);
        let mod_ranged_hit =
            wow_world_spell::spell_crit_and_resist::PLAYER_BASE_MOD_RANGED_HIT_CHANCE_LIKE_CPP
                + rating_bonus(wow_world_spell::spell_crit_and_resist::CR_HIT_RANGED_LIKE_CPP);
        let base_crit_pct = match spell_dmg_class {
            Some(wow_world_spell::spell_crit_and_resist::SPELL_DAMAGE_CLASS_MELEE_LIKE_CPP) => {
                stats.crit_pct
            }
            Some(wow_world_spell::spell_crit_and_resist::SPELL_DAMAGE_CLASS_RANGED_LIKE_CPP) => {
                stats.ranged_crit_pct
            }
            _ => stats.spell_crit_pct.get(school_idx).copied().unwrap_or(0.0),
        };
        (
            level,
            base_crit_pct,
            crit_mult,
            stats.spell_penetration,
            stats.mod_target_resistance,
            stats.armor_penetration_pct,
            stats.mod_target_physical_resistance,
            ignore_resist_normal_pct,
            stats.mainhand_expertise / 4.0,
            dodge_red_pct,
            ignore_resist_effects,
            crit_vs_health,
            mod_spell_hit,
            mod_melee_hit,
            mod_ranged_hit,
            hit_aura,
        )
    } else {
        (
            0,
            0.0,
            1.0,
            0,
            0,
            0.0,
            0,
            0.0,
            0.0,
            0.0,
            Vec::new(),
            Vec::new(),
            wow_world_spell::spell_crit_and_resist::PLAYER_BASE_MOD_SPELL_HIT_CHANCE_LIKE_CPP,
            wow_world_spell::spell_crit_and_resist::PLAYER_BASE_MOD_MELEE_HIT_CHANCE_LIKE_CPP,
            wow_world_spell::spell_crit_and_resist::PLAYER_BASE_MOD_RANGED_HIT_CHANCE_LIKE_CPP,
            0,
        )
    };
    let caster_ignore_target_resist_pct: i32 = caster_ignore_target_resist_effects
        .iter()
        .copied()
        .fold(0_i32, i32::saturating_add);
    let mut hit_flags = 0i32;

    // Si target es otra criatura — mutate canonical shared map state.
    let caster_pos_for_arc = if caster_is_session_player {
        host.hub_ref().player_position_like_cpp()
    } else {
        None
    };
    let mut reflected_damage_to_caster: Option<u32> = None;
    let mut reflect_removed_slots: Vec<u8> = Vec::new();
    let mut spell_miss_outcome: Option<
        wow_world_spell::spell_crit_and_resist::SpellHitOutcomeLikeCpp,
    > = None;
    let damage_outcome = host
        .core_mut()
        .mutate_world_creature(target_guid, |creature| {
            if !creature.is_alive() {
                debug!(
                    account = account_id,
                    creature = ?target_guid,
                    damage = damage_amount,
                    "Skipping spell damage because C++ EffectSchoolDMG requires alive target"
                );
                return None;
            }
            if !pierces_school_immunity
                && creature
                    .unit()
                    .subsystems()
                    .auras
                    .is_immuned_to_damage_school_like_cpp(spell_school_mask)
            {
                debug!(
                    account = account_id,
                    creature = ?target_guid,
                    school_mask = spell_school_mask,
                    "Target creature is immune to damage school"
                );
                spell_miss_outcome =
                    Some(wow_world_spell::spell_crit_and_resist::SpellHitOutcomeLikeCpp::Immune);
                return None;
            }
            if let Some(sid) = spell_id
                && caster_is_session_player
            {
                let (can_reflect, reflection_only_defends) =
                    wow_world_spell::spell_reflect_flags_like_cpp(
                        spell_store_for_crit.as_deref(),
                        sid,
                        difficulty,
                        difficulties_for_crit.as_deref(),
                        spell_dmg_class,
                    );
                if can_reflect {
                    let reflect_chance = wow_world_spell::victim_spell_reflect_chance_like_cpp(
                        &creature.unit().subsystems().auras,
                        spell_store_for_crit.as_deref(),
                        difficulties_for_crit.as_deref(),
                        spell_school_mask,
                    );
                    if wow_world_spell::spell_crit_and_resist::roll_spell_reflect_like_cpp(
                        reflect_chance,
                        rand::random::<f32>() * 100.0,
                    ) {
                        if reflection_only_defends {
                            spell_miss_outcome =
                                Some(wow_world_spell::spell_crit_and_resist::SpellHitOutcomeLikeCpp::Deflect);
                        } else {
                            let drop_outcome = wow_world_spell::consume_spell_reflect_charge_like_cpp(
                                &mut creature.unit_mut().subsystems_mut().auras,
                                spell_store_for_crit.as_deref(),
                                aura_options_for_reflect.as_deref(),
                                difficulties_for_crit.as_deref(),
                                spell_school_mask,
                            );
                            reflect_removed_slots = drop_outcome.removed_slots;
                            spell_miss_outcome =
                                Some(wow_world_spell::spell_crit_and_resist::SpellHitOutcomeLikeCpp::Reflect);
                            reflected_damage_to_caster = Some(damage_amount);
                        }
                        return None;
                    }
                }
            }
            // C++ `WorldObject::SpellHitResult` (`Object.cpp:2656-2669`): dispatch
            // `SPELL_DAMAGE_CLASS_NONE`, `Unit::MeleeSpellHitResult` (miss/resist/dodge/parry/block),
            // and `WorldObject::MagicSpellHitResult` (`55`/`186`/`117`/`287` + facing/`288`).
            let mut spell_blocked = false;
            if spell_id.is_some() && caster_is_session_player {
                let victim_has_caster_in_front_arc = caster_pos_for_arc.is_none_or(|cpos| {
                    wow_world_spell::victim_has_caster_in_front_arc_pi_like_cpp(
                        creature.unit().world().position(),
                        cpos,
                    )
                });
                let avoidance = creature.avoidance_like_cpp();
                let hit_inputs = wow_world_spell::SpellHitCheckInputsLikeCpp {
                    dmg_class: spell_dmg_class,
                    caster_level,
                    victim_level: creature.level(),
                    victim_is_player: false,
                    school_mask: spell_school_mask,
                    mechanic_mask: spell_mechanic_mask,
                    caster_mod_spell_hit_chance,
                    caster_mod_melee_hit_chance,
                    caster_mod_ranged_hit_chance,
                    caster_mod_hit_aura,
                    always_hit,
                    no_avoidance,
                    no_attack_miss,
                    no_active_defense,
                    no_attack_dodge,
                    no_attack_parry,
                    no_attack_block,
                    victim_is_controlled: creature
                        .unit()
                        .has_unit_state(wow_constants::UnitState::CONTROLLED.bits()),
                    victim_is_casting: false,
                    victim_is_totem: creature.is_totem_unit_type_like_cpp(),
                    victim_dodge_pct: avoidance.dodge_pct,
                    victim_parry_pct: avoidance.parry_pct,
                    victim_block_pct: avoidance.block_pct,
                    attacker_expertise_reduction_pct: caster_expertise_reduction_pct,
                    attacker_dodge_reduction_pct: caster_dodge_reduction_pct,
                    victim_has_caster_in_front_arc,
                    roll_0_to_9999: (rand::random::<u32>() % 10_000) as i32,
                };
                let hit_outcome = wow_world_spell::evaluate_spell_hit_result_like_cpp(
                    &creature.unit().subsystems().auras,
                    spell_store_for_crit.as_deref(),
                    difficulties_for_crit.as_deref(),
                    &hit_inputs,
                );
                if hit_outcome
                    == wow_world_spell::spell_crit_and_resist::SpellHitOutcomeLikeCpp::Block
                {
                    spell_blocked = true;
                } else if hit_outcome
                    != wow_world_spell::spell_crit_and_resist::SpellHitOutcomeLikeCpp::Hit
                {
                    debug!(
                        account = account_id,
                        creature = ?target_guid,
                        outcome = ?hit_outcome,
                        dmg_class = ?spell_dmg_class,
                        "Incoming player spell missed, resisted, or was avoided"
                    );
                    spell_miss_outcome = Some(hit_outcome);
                    return None;
                }
            }
            let victim_auras = &creature.unit().subsystems().auras;
            // C++ `Unit::MeleeDamageBonusTaken` / `Unit::SpellDamageBonusTaken` + AoE avoidance
            // (`Unit.cpp:6775-6858, 7670-7777, 11641-11648`).
            let bypass_slice: &[i32] = if caster_is_session_player {
                &caster_ignore_target_resist_effects
            } else {
                &[]
            };
            let modified_damage = if let Some(sid) = spell_id
                && matches!(
                    spell_dmg_class,
                    Some(
                        wow_world_spell::spell_crit_and_resist::SPELL_DAMAGE_CLASS_MELEE_LIKE_CPP
                            | wow_world_spell::spell_crit_and_resist::SPELL_DAMAGE_CLASS_RANGED_LIKE_CPP
                    )
                ) {
                let is_ranged = spell_dmg_class
                    == Some(wow_world_spell::spell_crit_and_resist::SPELL_DAMAGE_CLASS_RANGED_LIKE_CPP);
                let (flat, mult) = wow_world_spell::victim_melee_spell_damage_taken_like_cpp(
                    victim_auras,
                    spell_store_for_crit.as_deref(),
                    difficulties_for_crit.as_deref(),
                    class_options_for_crit.as_deref(),
                    caster_guid,
                    spell_school_mask,
                    sid,
                    difficulty,
                    spell_mechanic_mask,
                    is_ranged,
                    false,
                    bypass_slice,
                );
                wow_world_spell::apply_melee_damage_bonus_taken_like_cpp(damage_amount, flat, mult)
            } else {
                let victim_flat_mod = if spell_id.is_none() {
                    victim_auras.damage_taken_flat_modifier_like_cpp(spell_school_mask)
                } else {
                    0
                };
                let victim_pct_mult = wow_world_spell::victim_spell_damage_taken_multiplier_like_cpp(
                    victim_auras,
                    spell_store_for_crit.as_deref(),
                    difficulties_for_crit.as_deref(),
                    class_options_for_crit.as_deref(),
                    caster_guid,
                    spell_school_mask,
                    spell_id.unwrap_or(0),
                    difficulty,
                    spell_mechanic_mask,
                    ignore_damage_taken_modifiers,
                    false,
                    bypass_slice,
                );
                if victim_flat_mod != 0 || (victim_pct_mult - 1.0).abs() > 1e-5 {
                    let with_flat =
                        (i64::from(damage_amount) + i64::from(victim_flat_mod)).max(0);
                    ((with_flat as f64) * f64::from(victim_pct_mult))
                        .round()
                        .clamp(0.0, f64::from(u32::MAX)) as u32
                } else {
                    damage_amount
                }
            };
            let modified_damage = if spell_is_aoe && modified_damage > 0 {
                let aoe_mult = wow_world_spell::victim_aoe_damage_avoidance_multiplier_like_cpp(
                    victim_auras,
                    spell_store_for_crit.as_deref(),
                    difficulties_for_crit.as_deref(),
                    spell_school_mask,
                    !caster_guid.is_player(),
                );
                ((modified_damage as f32) * aoe_mult).clamp(0.0, u32::MAX as f32) as u32
            } else {
                modified_damage
            };
            // C++ `Unit::CalculateSpellDamageTaken` (`Unit.cpp:1154-1155, 1614-1686`):
            // apply physical armor mitigation before crit & block unless bleed/ignore-armor.
            let post_armor_damage = if wow_world_spell::spell_crit_and_resist::is_damage_reduced_by_armor_like_cpp(
                spell_school_mask,
                spell_mechanic_mask,
                ignore_damage_taken_modifiers,
                unaffected_by_invulnerability,
            ) {
                let victim_armor = creature.combat_log_stats_like_cpp().armor;
                let bypass_armor_pct = victim_auras.total_aura_modifier_for_caster_like_cpp(
                    wow_data::spell::aura_types::SPELL_AURA_BYPASS_ARMOR_FOR_CASTER,
                    caster_guid,
                ) as f32;
                wow_world_spell::melee_damage::armor_reduced_damage_like_cpp(
                    modified_damage,
                    caster_level.max(1),
                    creature.level(),
                    victim_armor,
                    caster_armor_penetration_pct,
                    caster_mod_target_physical_resistance,
                    caster_ignore_target_resist_normal_pct,
                    bypass_armor_pct,
                )
            } else {
                modified_damage
            };
            // C++ `Unit::SpellCritChanceTaken` & `Unit::SpellCriticalDamageBonus` (`Unit.cpp:9418-9455`):
            // melee/ranged specials crit for 2.0x, magic spells crit for WotLK 1.5x.
            let effective_crit_pct = if caster_is_session_player
                && let Some(sid) = spell_id
            {
                let vs_health = wow_world_spell::eval_crit_chance_versus_target_health_like_cpp(
                    &caster_crit_vs_health_auras,
                    creature.current_health(),
                    creature.max_health(),
                );
                let ability_crit = spell_store_for_crit.as_deref().map_or(0.0, |store| {
                    wow_world_spell::crit_chance_for_caster_with_abilities_like_cpp(
                        victim_auras.runtime_applications_like_cpp(),
                        store,
                        difficulties_for_crit.as_deref(),
                        class_options_for_crit.as_deref(),
                        caster_guid,
                        sid,
                        0,
                    )
                });
                (caster_crit_pct
                    + victim_auras.spell_crit_chance_taken_aura_bonus_like_cpp(caster_guid)
                    + ability_crit
                    + vs_health)
                .max(0.0)
            } else {
                0.0
            };
            let post_crit_damage = if !cant_crit
                && effective_crit_pct > 0.0
                && wow_world_spell::spell_crit_and_resist::roll_spell_crit_like_cpp(
                    effective_crit_pct,
                    rand::random::<f32>() * 100.0,
                ) {
                hit_flags |= wow_world_spell::spell_crit_and_resist::SPELL_HIT_TYPE_CRIT_LIKE_CPP;
                let victim_crit_damage_taken_pct = victim_auras
                    .total_aura_modifier_for_caster_like_cpp(
                        wow_data::spell::aura_types::SPELL_AURA_MOD_CRITICAL_DAMAGE_TAKEN_FROM_CASTER,
                        caster_guid,
                    );
                wow_world_spell::spell_crit_and_resist::spell_critical_damage_bonus_with_dmg_class_like_cpp(
                    post_armor_damage,
                    spell_dmg_class,
                    caster_crit_damage_mult,
                    0.0,
                    victim_crit_damage_taken_pct,
                )
            } else {
                post_armor_damage
            };
            // C++ `Unit::CalculateSpellDamageTaken` (`Unit.cpp:1182-1196`): physical weapon specials
            // can crit AND be blocked; subtract blocked damage and publish `shield_block`.
            let (pre_resist_damage, shield_block_amount) = if spell_blocked {
                let block_crit_pct = wow_world_spell::victim_block_crit_chance_like_cpp(
                    victim_auras,
                    spell_store_for_crit.as_deref(),
                    difficulties_for_crit.as_deref(),
                );
                let block_crit =
                    block_crit_pct > 0 && rand::random::<f32>() * 100.0 < block_crit_pct as f32;
                wow_world_spell::melee_rules::melee_special_block_damage_like_cpp(
                    post_crit_damage,
                    false,
                    0,
                    block_crit,
                )
            } else {
                (post_crit_damage, 0)
            };
            let resisted_amount = if caster_is_session_player && spell_id.is_some() {
                let victim_level = creature.level();
                let average_resist = wow_world_spell::spell_crit_and_resist::calculate_average_resist_reduction_like_cpp(
                    0.0,
                    caster_mod_target_resistance,
                    caster_spell_penetration,
                    spell_school_mask,
                    caster_level,
                    victim_level,
                    false,
                );
                if average_resist > 0.0 {
                    wow_world_spell::spell_crit_and_resist::calc_spell_resisted_damage_with_roll_like_cpp(
                        pre_resist_damage,
                        spell_school_mask,
                        true,
                        average_resist,
                        caster_ignore_target_resist_pct,
                        rand::random::<f32>(),
                    )
                } else {
                    0
                }
            } else {
                0
            };
            let post_resist = pre_resist_damage.saturating_sub(resisted_amount);
            let (school_absorbed, _) = creature
                .unit_mut()
                .subsystems_mut()
                .auras
                .consume_school_absorb_like_cpp(spell_school_mask, post_resist);
            let after_school_absorb = post_resist.saturating_sub(school_absorbed);
            let mut target_mana = u32::try_from(creature.unit().data().power[0]).unwrap_or(0);
            let initial_mana = target_mana;
            let (mana_absorbed, _) = creature
                .unit_mut()
                .subsystems_mut()
                .auras
                .consume_mana_shield_like_cpp(
                    spell_school_mask,
                    after_school_absorb,
                    &mut target_mana,
                );
            if target_mana != initial_mana {
                creature
                    .unit_mut()
                    .set_power(wow_constants::PowerType::Mana, target_mana as i32);
            }
            let absorbed_amount = school_absorbed.saturating_add(mana_absorbed);
            let final_damage = post_resist.saturating_sub(absorbed_amount);
            info!(
                account = account_id,
                creature = ?target_guid,
                damage = final_damage,
                absorbed = absorbed_amount,
                resisted = resisted_amount,
                crit = (hit_flags & wow_world_spell::spell_crit_and_resist::SPELL_HIT_TYPE_CRIT_LIKE_CPP) != 0,
                "Dealt damage to creature"
            );

            if caster_rewards_session_player {
                creature.set_tapped_by_player(player_guid, &tap_group_guids);
            }
            // C++ `SpellNonMeleeDamage::preHitHealth`, read before
            // `DealDamage` so the log can report the overkill.
            let pre_hit_health = creature.current_hp();
            let died = creature.take_damage_before_death_state_like_cpp(final_damage);
            let newly_engaged = !died
                && final_damage > 0
                && !suppress_harmful_threat
                && !(no_initial_threat && !creature.is_in_combat())
                && creature.ai_ownership().combat_target.is_none();
            let pending_threat = if !died
                && final_damage > 0
                && !suppress_harmful_threat
                && !(no_initial_threat && !creature.is_in_combat())
            {
                // C++ `Spell::DoAllEffectOnTarget` calls `Unit::AtTargetAttacked`, then
                // `Unit::DealDamage` adds threat via `ThreatManager::AddThreat` (which
                // resolves Misdirection/Tricks redirects before selecting the initial victim).
                Some(final_damage as f32 * spell_threat_pct_mod * caster_school_threat_mod)
            } else {
                None
            };
            let kill_info = if died {
                let combat = &mut creature.unit_mut().subsystems_mut().combat;
                combat.clear_threat();
                combat.clear_attackers();
                info!(
                    "Creature {} (entry={}) killed",
                    target_guid,
                    creature.entry()
                );
                let move_stop =
                    wow_world_core::creature_movement::CreatureMovementLikeCpp::canonical_like_cpp(
                        creature,
                    )
                    .stop_move_spline_like_cpp()
                    .map(|stop| {
                        MonsterMoveStop {
                            mover_guid: target_guid,
                            current_pos: stop.position,
                            spline_id: stop.spline_id,
                        }
                        .to_bytes()
                    });
                Some((creature.entry(), target_guid, move_stop))
            } else {
                None
            };
            Some((
                kill_info,
                creature.unit().values_update(),
                pending_threat,
                newly_engaged.then(|| creature.entry()),
                pre_hit_health,
                pre_resist_damage,
                final_damage,
                absorbed_amount,
                resisted_amount,
                shield_block_amount,
            ))
        })
        .ok_or("Target creature not found")?;
    let Some((
        kill_info,
        mut values_update,
        pending_threat,
        newly_engaged_entry,
        pre_hit_health,
        pre_resist_damage,
        final_damage,
        absorbed_amount,
        resisted_amount,
        shield_block_amount,
    )) = damage_outcome
    else {
        crate::pvp_kill_reward::deliver_spell_miss_and_reflect_to_caster_like_cpp(
            host,
            spell_id,
            caster_guid,
            target_guid,
            cast_id,
            spell_visual_id,
            spell_school_mask,
            hit_flags,
            spell_miss_outcome,
            reflected_damage_to_caster,
            &reflect_removed_slots,
            false,
        );
        return Ok(());
    };

    if caster_is_session_player && final_damage > 0 {
        let _ = crate::roll_combat_durability_wear_like_cpp(host, spell_no_durability_loss);
        let (bg_map_id, bg_instance_id) = host.core().current_runtime_map_key_like_cpp();
        if wow_world_instances::is_battleground_or_arena_map_like_cpp(bg_map_id) {
            wow_world_instances::bg_match_record_damage_done_like_cpp(
                bg_map_id,
                bg_instance_id,
                player_guid,
                None,
                final_damage,
            );
        }
        // C++ `Unit::DealDamage` (`Unit.cpp:925`): cap effective damage at pre-hit health.
        let effective_damage = u64::from(final_damage.min(pre_hit_health));
        if effective_damage > 0 {
            let _ = host.hub_ref().update_damage_or_heal_criteria_like_cpp(
                wow_world_core::session::CriteriaTypeLikeCpp::DamageDealt,
                effective_damage,
                false,
            );
        }
    }

    // C++ `Unit::DealSpellDamage` sends the combat log for the hit before
    // the kill cascade (`Unit.cpp:1250-1260`, `Unit::SendSpellNonMeleeDamageLog`
    // `Unit.cpp:5353-5380`), carrying `resisted` and `SPELL_HIT_TYPE_CRIT` (`0x02`).
    if let Some(spell_id) = spell_id {
        if spell_id > 0 {
            wow_world_core::session::dispatch_combat_smart_ai_hook_like_cpp(
                host.core(),
                wow_world_core::session::SmartCombatHookEventLikeCpp::SpellHit {
                    target_guid,
                    caster_guid: Some(caster_guid),
                    spell_id: spell_id as u32,
                    school_mask: u32::from(spell_school_mask.max(1)),
                },
            );
        }
        let damage = final_damage.min(i32::MAX as u32) as i32;
        let original_damage = pre_resist_damage.min(i32::MAX as u32) as i32;
        let resisted = resisted_amount.min(i32::MAX as u32) as i32;
        let log = wow_packet::packets::combat::SpellNonMeleeDamageLog {
            target: target_guid,
            caster: caster_guid,
            cast_id,
            spell_id,
            visual_id: spell_visual_id.min(i32::MAX as u32) as i32,
            damage,
            original_damage,
            overkill: if final_damage > pre_hit_health {
                i32::try_from(final_damage - pre_hit_health).unwrap_or(i32::MAX)
            } else {
                -1
            },
            school_mask: spell_school_mask.min(u32::from(u8::MAX)) as u8,
            absorbed: absorbed_amount.min(i32::MAX as u32) as i32,
            resisted,
            shield_block: shield_block_amount.min(i32::MAX as u32) as i32,
            periodic: false,
            flags: hit_flags,
        };
        if caster_is_session_player {
            let (spell, mut hub) = host.split_spell_state_mut();
            spell.publish_player_damage_log_like_cpp(&mut hub, &log);
        } else {
            host.send_packet(&log);
        }
    }
    if let Some(raw_threat) = pending_threat {
        let applied =
            wow_world_entities::apply_creature_threat_delta_with_redirects_from_core_like_cpp(
                host.core(),
                target_guid,
                caster_guid,
                raw_threat,
                false,
                caster_detaunted_by_target,
                caster_total_threat_mod,
            );
        if applied.is_none() {
            let _ = host
                .core_mut()
                .mutate_world_creature(target_guid, |creature| {
                    let combat = &mut creature.unit_mut().subsystems_mut().combat;
                    combat.add_threat(caster_guid, raw_threat);
                    if caster_detaunted_by_target {
                        let _ = combat.set_threat_taunt_state(
                            caster_guid,
                            wow_entities::ThreatTauntState::Detaunt,
                        );
                    }
                    if caster_total_threat_mod != 0 {
                        let _ =
                            combat.set_threat_temp_modifier(caster_guid, caster_total_threat_mod);
                    }
                });
        }
    }
    if let Some(target_entry) = newly_engaged_entry {
        let pull_victim = host
            .core_mut()
            .mutate_world_creature(target_guid, |creature| {
                let victim = creature
                    .unit()
                    .subsystems()
                    .combat
                    .sorted_threat_guids()
                    .first()
                    .copied()
                    .unwrap_or(caster_guid);
                if creature.ai_ownership().combat_target.is_none() {
                    creature.enter_combat(victim);
                }
                victim
            })
            .unwrap_or(caster_guid);
        host.publish_spell_pull_attack_start_like_cpp(target_guid, pull_victim);
        // C++ `CreatureGroup::MemberEngagingTarget` (`CreatureGroups.cpp:226-260`, Wave P2.213):
        // propagate initial aggro across formation companions (`FLAG_MEMBERS_ASSIST_LEADER` /
        // `FLAG_LEADER_ASSISTS_MEMBER`) and notify attack start outside `MapManager`.
        let formation_assisted: Vec<ObjectGuid> = host
            .core()
            .current_canonical_player_map_key_like_cpp()
            .and_then(|key| {
                let lock = host.core().canonical_map_manager.as_ref()?;
                let mut guard = lock.lock().ok()?;
                let managed = guard.find_map_mut(key.map_id, key.instance_id)?;
                Some(
                    managed
                        .map_mut()
                        .propagate_formation_aggro_like_cpp(target_guid, caster_guid),
                )
            })
            .unwrap_or_default();
        for companion_guid in formation_assisted {
            host.publish_spell_pull_attack_start_like_cpp(companion_guid, caster_guid);
        }
        let (boss_map_id, boss_instance_id) = host.core().current_runtime_map_key_like_cpp();
        let _ = wow_world_instances::instance_script_register_for_map_like_cpp(
            boss_map_id,
            boss_instance_id,
        );
        if let Some(res) = wow_world_instances::engage_active_boss_encounter_like_cpp(
            wow_world_instances::global_active_boss_encounter_registry_like_cpp(),
            boss_map_id,
            boss_instance_id,
            target_guid,
            target_entry,
            wow_world_instances::raid_difficulty_from_map_like_cpp(difficulty),
        ) {
            wow_world_instances::push_pending_boss_encounter_actions_like_cpp(
                boss_map_id,
                boss_instance_id,
                target_guid,
                res.remaining_actions,
            );
        }
    }

    if kill_info.is_none() && (final_damage > 0 || absorbed_amount > 0) {
        let _ = wow_world_spell::interrupt_creature_auras_on_damage_like_cpp(
            host,
            target_guid,
            spell_id,
            true,
            final_damage > 0,
            true,
        );
    }

    // Process creature death outside the mutable borrow
    if let Some((entry, guid, move_stop)) = kill_info {
        crate::creature_damage_kill::finalize_creature_spell_kill_like_cpp(
            host,
            item_guid_generator,
            caster_guid,
            player_guid,
            caster_rewards_session_player,
            entry,
            guid,
            move_stop,
            &mut values_update,
        )
        .await;
    }

    if host
        .core()
        .client_visible_guids_like_cpp
        .contains(&target_guid)
        && let Some(update) =
            WorldEntitiesHostLikeCpp::represented_unit_values_update_to_update_object_like_cpp(
                host,
                target_guid,
                host.core().player_map_id_like_cpp(),
                &values_update,
            )
    {
        host.send_packet(&update);
    }

    Ok(())
}
