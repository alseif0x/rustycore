// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ 3.4.3 `Spell::SelectSpellTargets` multi-target unit selection
//! (`SelectImplicitAreaTargets`, `SelectImplicitConeTargets`, `SelectImplicitChainTargets`,
//! `SearchChainTargets`, and AoE damage target cap) for Wave P2.188.
//!
//! C++ anchors:
//! - `Spell.h:73` (`AOE_DAMAGE_TARGET_CAP = 20`)
//! - `Spell.cpp:962-965, 1287-1469, 1815-1847, 2188-2306, 8307-8361, 9090-9133`

use std::collections::HashSet;
use std::f32::consts::PI;

use wow_core::{ObjectGuid, Position};
use wow_data::spell::{attributes, implicit_targets as tgt, spell_effect_types};
use wow_entities::{LineOfSightOptions, Player, Unit};
use wow_packet::packets::spell::SpellTargetData;

use super::SpellExecutionHostLikeCpp;

/// C++ `AOE_DAMAGE_TARGET_CAP` (`Spell.h:73`): WotLK 3.4.3 player AoE damage
/// cap (`damage = damage * 20 / targetCount` when `targetCount > 20`).
pub const AOE_DAMAGE_TARGET_CAP_LIKE_CPP: usize = 20;

/// Single unit target resolved for a spell effect, along with its C++
/// `m_damageMultipliers[effIndex]` factor (`1.0` for non-chain / primary target,
/// compounded by `EffectChainAmplitude` per jump for chain spells).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedEffectUnitTargetLikeCpp {
    pub guid: ObjectGuid,
    pub chain_multiplier: f32,
}

/// Multi-target resolution output for a single cast (`Spell::SelectSpellTargets`).
#[derive(Debug, Clone, Default)]
pub struct ResolvedMultiTargetsLikeCpp {
    /// Per-effect resolved unit targets (`effect_index -> targets`).
    /// Only populated for effects that resolved multi-target (area/cone/chain) lists.
    pub by_effect: Vec<(u32, Vec<ResolvedEffectUnitTargetLikeCpp>)>,
    /// True if at least one effect on the spell uses multi-target selection.
    pub has_multi_target_effects: bool,
    /// Deduplicated hit target list for `SMSG_SPELL_GO` when `has_multi_target_effects` is true.
    pub hit_targets: Vec<ObjectGuid>,
}

impl ResolvedMultiTargetsLikeCpp {
    /// Return resolved targets for `effect_index`, falling back to `default_target`
    /// with multiplier `1.0` for single-target effects.
    pub fn targets_for_effect(
        &self,
        effect_index: u32,
        default_target: ObjectGuid,
    ) -> Vec<ResolvedEffectUnitTargetLikeCpp> {
        if let Some((_, list)) = self.by_effect.iter().find(|(idx, _)| *idx == effect_index) {
            return list.clone();
        }
        if default_target.is_empty() {
            Vec::new()
        } else {
            vec![ResolvedEffectUnitTargetLikeCpp {
                guid: default_target,
                chain_multiplier: 1.0,
            }]
        }
    }

    /// True if `effect_index` was resolved through multi-target area/cone/chain selection.
    pub fn effect_is_multi_target(&self, effect_index: u32) -> bool {
        self.by_effect.iter().any(|(idx, _)| *idx == effect_index)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TargetCheckRelationLikeCpp {
    Enemy,
    Ally,
    Party,
    Raid,
    RaidClass,
    Entry,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MultiTargetSelectionKindLikeCpp {
    Area {
        reference: AreaReferenceLikeCpp,
        relation: TargetCheckRelationLikeCpp,
        furthest_first: bool,
    },
    Cone {
        to_dest: bool,
        default_180: bool,
        relation: TargetCheckRelationLikeCpp,
    },
    Chain {
        is_chain_heal: bool,
        relation: TargetCheckRelationLikeCpp,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AreaReferenceLikeCpp {
    Caster,
    Src,
    Dest,
    Target,
}

/// Classify a C++ `Targets` implicit target ID into area/cone selection metadata.
pub(crate) fn classify_area_or_cone_target_like_cpp(
    implicit_target: u32,
) -> Option<(bool, TargetCheckRelationLikeCpp)> {
    match implicit_target {
        tgt::TARGET_UNIT_SRC_AREA_ENEMY
        | tgt::TARGET_UNIT_DEST_AREA_ENEMY
        | tgt::TARGET_DEST_DYNOBJ_ENEMY
        | tgt::TARGET_UNIT_SRC_AREA_FURTHEST_ENEMY => {
            Some((false, TargetCheckRelationLikeCpp::Enemy))
        }
        tgt::TARGET_UNIT_SRC_AREA_ALLY
        | tgt::TARGET_UNIT_DEST_AREA_ALLY
        | tgt::TARGET_DEST_DYNOBJ_ALLY => Some((false, TargetCheckRelationLikeCpp::Ally)),
        tgt::TARGET_UNIT_CASTER_AREA_PARTY
        | tgt::TARGET_UNIT_SRC_AREA_PARTY
        | tgt::TARGET_UNIT_DEST_AREA_PARTY
        | tgt::TARGET_UNIT_LASTTARGET_AREA_PARTY => {
            Some((false, TargetCheckRelationLikeCpp::Party))
        }
        tgt::TARGET_UNIT_CASTER_AREA_RAID | tgt::TARGET_UNIT_TARGET_ALLY_OR_RAID => {
            Some((false, TargetCheckRelationLikeCpp::Raid))
        }
        tgt::TARGET_UNIT_TARGET_AREA_RAID_CLASS => {
            Some((false, TargetCheckRelationLikeCpp::RaidClass))
        }
        tgt::TARGET_UNIT_SRC_AREA_ENTRY | tgt::TARGET_UNIT_DEST_AREA_ENTRY => {
            Some((false, TargetCheckRelationLikeCpp::Entry))
        }
        tgt::TARGET_UNIT_CONE_ENEMY_24
        | tgt::TARGET_UNIT_CONE_180_DEG_ENEMY
        | tgt::TARGET_UNIT_CONE_CASTER_TO_DEST_ENEMY => {
            Some((true, TargetCheckRelationLikeCpp::Enemy))
        }
        tgt::TARGET_UNIT_CONE_ALLY | tgt::TARGET_UNIT_CONE_CASTER_TO_DEST_ALLY => {
            Some((true, TargetCheckRelationLikeCpp::Ally))
        }
        tgt::TARGET_UNIT_CONE_ENTRY | tgt::TARGET_UNIT_CONE_CASTER_TO_DEST_ENTRY => {
            Some((true, TargetCheckRelationLikeCpp::Entry))
        }
        _ => None,
    }
}

fn classify_effect_multi_target_like_cpp(
    effect: &wow_data::SpellEffectInfo,
) -> Option<(MultiTargetSelectionKindLikeCpp, bool)> {
    // PersistentAreaAura spawns a DynamicObject rather than applying direct hits during SpellGo.
    if effect.effect == spell_effect_types::SPELL_EFFECT_PERSISTENT_AREA_AURA {
        return None;
    }
    // Check TargetB first when TargetA is a source/dest anchor (e.g., TargetA=22 TARGET_SRC_CASTER,
    // TargetB=15 TARGET_UNIT_SRC_AREA_ENEMY; or TargetA=18/53/62, TargetB=16).
    for (slot_is_b, raw) in [
        (true, effect.implicit_target_2),
        (false, effect.implicit_target_1),
    ] {
        let kind = match raw {
            tgt::TARGET_UNIT_SRC_AREA_ENEMY => Some(MultiTargetSelectionKindLikeCpp::Area {
                reference: AreaReferenceLikeCpp::Src,
                relation: TargetCheckRelationLikeCpp::Enemy,
                furthest_first: false,
            }),
            tgt::TARGET_UNIT_DEST_AREA_ENEMY => Some(MultiTargetSelectionKindLikeCpp::Area {
                reference: AreaReferenceLikeCpp::Dest,
                relation: TargetCheckRelationLikeCpp::Enemy,
                furthest_first: false,
            }),
            tgt::TARGET_UNIT_SRC_AREA_FURTHEST_ENEMY => {
                Some(MultiTargetSelectionKindLikeCpp::Area {
                    reference: AreaReferenceLikeCpp::Src,
                    relation: TargetCheckRelationLikeCpp::Enemy,
                    furthest_first: true,
                })
            }
            tgt::TARGET_UNIT_SRC_AREA_ALLY => Some(MultiTargetSelectionKindLikeCpp::Area {
                reference: AreaReferenceLikeCpp::Src,
                relation: TargetCheckRelationLikeCpp::Ally,
                furthest_first: false,
            }),
            tgt::TARGET_UNIT_DEST_AREA_ALLY => Some(MultiTargetSelectionKindLikeCpp::Area {
                reference: AreaReferenceLikeCpp::Dest,
                relation: TargetCheckRelationLikeCpp::Ally,
                furthest_first: false,
            }),
            tgt::TARGET_UNIT_CASTER_AREA_PARTY => Some(MultiTargetSelectionKindLikeCpp::Area {
                reference: AreaReferenceLikeCpp::Caster,
                relation: TargetCheckRelationLikeCpp::Party,
                furthest_first: false,
            }),
            tgt::TARGET_UNIT_SRC_AREA_PARTY => Some(MultiTargetSelectionKindLikeCpp::Area {
                reference: AreaReferenceLikeCpp::Src,
                relation: TargetCheckRelationLikeCpp::Party,
                furthest_first: false,
            }),
            tgt::TARGET_UNIT_DEST_AREA_PARTY => Some(MultiTargetSelectionKindLikeCpp::Area {
                reference: AreaReferenceLikeCpp::Dest,
                relation: TargetCheckRelationLikeCpp::Party,
                furthest_first: false,
            }),
            tgt::TARGET_UNIT_LASTTARGET_AREA_PARTY => Some(MultiTargetSelectionKindLikeCpp::Area {
                reference: AreaReferenceLikeCpp::Target,
                relation: TargetCheckRelationLikeCpp::Party,
                furthest_first: false,
            }),
            tgt::TARGET_UNIT_CASTER_AREA_RAID => Some(MultiTargetSelectionKindLikeCpp::Area {
                reference: AreaReferenceLikeCpp::Caster,
                relation: TargetCheckRelationLikeCpp::Raid,
                furthest_first: false,
            }),
            tgt::TARGET_UNIT_TARGET_AREA_RAID_CLASS => {
                Some(MultiTargetSelectionKindLikeCpp::Area {
                    reference: AreaReferenceLikeCpp::Target,
                    relation: TargetCheckRelationLikeCpp::RaidClass,
                    furthest_first: false,
                })
            }
            tgt::TARGET_UNIT_TARGET_ALLY_OR_RAID => Some(MultiTargetSelectionKindLikeCpp::Area {
                reference: AreaReferenceLikeCpp::Target,
                relation: TargetCheckRelationLikeCpp::Raid,
                furthest_first: false,
            }),
            tgt::TARGET_UNIT_SRC_AREA_ENTRY => Some(MultiTargetSelectionKindLikeCpp::Area {
                reference: AreaReferenceLikeCpp::Src,
                relation: TargetCheckRelationLikeCpp::Entry,
                furthest_first: false,
            }),
            tgt::TARGET_UNIT_DEST_AREA_ENTRY => Some(MultiTargetSelectionKindLikeCpp::Area {
                reference: AreaReferenceLikeCpp::Dest,
                relation: TargetCheckRelationLikeCpp::Entry,
                furthest_first: false,
            }),
            tgt::TARGET_UNIT_CONE_ENEMY_24 => Some(MultiTargetSelectionKindLikeCpp::Cone {
                to_dest: false,
                default_180: false,
                relation: TargetCheckRelationLikeCpp::Enemy,
            }),
            tgt::TARGET_UNIT_CONE_180_DEG_ENEMY => Some(MultiTargetSelectionKindLikeCpp::Cone {
                to_dest: false,
                default_180: true,
                relation: TargetCheckRelationLikeCpp::Enemy,
            }),
            tgt::TARGET_UNIT_CONE_ALLY => Some(MultiTargetSelectionKindLikeCpp::Cone {
                to_dest: false,
                default_180: false,
                relation: TargetCheckRelationLikeCpp::Ally,
            }),
            tgt::TARGET_UNIT_CONE_ENTRY => Some(MultiTargetSelectionKindLikeCpp::Cone {
                to_dest: false,
                default_180: false,
                relation: TargetCheckRelationLikeCpp::Entry,
            }),
            tgt::TARGET_UNIT_CONE_CASTER_TO_DEST_ENEMY => {
                Some(MultiTargetSelectionKindLikeCpp::Cone {
                    to_dest: true,
                    default_180: false,
                    relation: TargetCheckRelationLikeCpp::Enemy,
                })
            }
            tgt::TARGET_UNIT_CONE_CASTER_TO_DEST_ALLY => {
                Some(MultiTargetSelectionKindLikeCpp::Cone {
                    to_dest: true,
                    default_180: false,
                    relation: TargetCheckRelationLikeCpp::Ally,
                })
            }
            tgt::TARGET_UNIT_CONE_CASTER_TO_DEST_ENTRY => {
                Some(MultiTargetSelectionKindLikeCpp::Cone {
                    to_dest: true,
                    default_180: false,
                    relation: TargetCheckRelationLikeCpp::Entry,
                })
            }
            tgt::TARGET_UNIT_TARGET_CHAINHEAL_ALLY if effect.chain_targets > 1 => {
                Some(MultiTargetSelectionKindLikeCpp::Chain {
                    is_chain_heal: true,
                    relation: TargetCheckRelationLikeCpp::Ally,
                })
            }
            tgt::TARGET_UNIT_TARGET_ENEMY if effect.chain_targets > 1 => {
                Some(MultiTargetSelectionKindLikeCpp::Chain {
                    is_chain_heal: false,
                    relation: TargetCheckRelationLikeCpp::Enemy,
                })
            }
            tgt::TARGET_UNIT_TARGET_ALLY | tgt::TARGET_UNIT_TARGET_PARTY
                if effect.chain_targets > 1 =>
            {
                Some(MultiTargetSelectionKindLikeCpp::Chain {
                    is_chain_heal: true,
                    relation: TargetCheckRelationLikeCpp::Ally,
                })
            }
            _ => None,
        };
        if let Some(kind) = kind {
            return Some((kind, slot_is_b));
        }
    }
    None
}

/// C++ `Spell::DoEffectOnLaunchTarget` (`Spell.cpp:8326-8327`) player AoE damage cap
/// and `m_damageMultipliers[effIndex]` chain decay scaling (`Spell.cpp:8351-8357`).
pub(crate) fn scale_multi_target_amount_like_cpp(
    base_amount: u32,
    chain_multiplier: f32,
    target_count: usize,
    apply_player_aoe_cap: bool,
) -> u32 {
    if base_amount == 0 {
        return 0;
    }
    let mut scaled = base_amount;
    if apply_player_aoe_cap && target_count > AOE_DAMAGE_TARGET_CAP_LIKE_CPP {
        scaled = ((u64::from(scaled) * (AOE_DAMAGE_TARGET_CAP_LIKE_CPP as u64))
            / (target_count as u64)) as u32;
    }
    if (chain_multiplier - 1.0).abs() > f32::EPSILON {
        scaled = ((scaled as f32) * chain_multiplier).max(0.0).floor() as u32;
    }
    scaled
}

/// Evaluate whether `candidate` matches C++ `SpellTargetCheckTypes` relative to `caster`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn unit_matches_target_relation_like_cpp(
    caster_guid: ObjectGuid,
    caster_unit: &Unit,
    caster_player: Option<&Player>,
    primary_target_class: Option<u8>,
    candidate_guid: ObjectGuid,
    candidate_unit: &Unit,
    candidate_player: Option<&Player>,
    relation: TargetCheckRelationLikeCpp,
    group_members: Option<&[ObjectGuid]>,
    faction_templates: Option<&wow_data::progression_rewards::FactionTemplateStore>,
) -> bool {
    let caster_faction = caster_unit.data().faction_template as u32;
    let cand_faction = candidate_unit.data().faction_template as u32;
    let is_friendly = |same_self: bool| -> bool {
        if same_self {
            return true;
        }
        if let Some(store) = faction_templates
            && let (Some(cf), Some(tf)) = (store.get(caster_faction), store.get(cand_faction))
        {
            if cf.is_hostile_to_like_cpp(tf) || tf.is_hostile_to_like_cpp(cf) {
                return false;
            }
            if cf.is_friendly_to_like_cpp(tf) || tf.is_friendly_to_like_cpp(cf) {
                return true;
            }
        }
        // Lightweight fallback when FactionTemplateStore is absent: players are
        // friendly to players unless hostile templates say otherwise; creatures
        // with matching faction template are friendly.
        if caster_guid.is_player() && candidate_guid.is_player() {
            caster_faction == 0 || cand_faction == 0 || caster_faction == cand_faction
        } else if caster_faction != 0 && caster_faction == cand_faction {
            true
        } else {
            false
        }
    };
    let is_hostile = || -> bool {
        if candidate_guid == caster_guid {
            return false;
        }
        if let Some(store) = faction_templates
            && let (Some(cf), Some(tf)) = (store.get(caster_faction), store.get(cand_faction))
        {
            if cf.is_friendly_to_like_cpp(tf) || tf.is_friendly_to_like_cpp(cf) {
                return false;
            }
            return cf.is_hostile_to_like_cpp(tf)
                || tf.is_hostile_to_like_cpp(cf)
                || (!candidate_guid.is_player() && !cf.is_friendly_to_like_cpp(tf));
        }
        // Fallback without FactionTemplateStore: players can hit creatures (and
        // non-same-group opposing players); creatures can hit players.
        if caster_guid.is_player() {
            !candidate_guid.is_player()
        } else {
            candidate_guid.is_player()
        }
    };
    let in_same_raid = || -> bool {
        if candidate_guid == caster_guid {
            return true;
        }
        if let Some(members) = group_members
            && members.contains(&candidate_guid)
        {
            return true;
        }
        if let (Some(cp), Some(tp)) = (caster_player, candidate_player)
            && let (Some(cg), Some(tg)) = (&cp.gameplay_state().group, &tp.gameplay_state().group)
        {
            return !cg.group_guid.is_empty() && cg.group_guid == tg.group_guid;
        }
        false
    };
    let in_same_party = || -> bool {
        if candidate_guid == caster_guid {
            return true;
        }
        if let (Some(cp), Some(tp)) = (caster_player, candidate_player)
            && let (Some(cg), Some(tg)) = (&cp.gameplay_state().group, &tp.gameplay_state().group)
        {
            return !cg.group_guid.is_empty()
                && cg.group_guid == tg.group_guid
                && cg.subgroup == tg.subgroup;
        }
        if let Some(members) = group_members
            && members.contains(&candidate_guid)
        {
            return true;
        }
        false
    };

    match relation {
        TargetCheckRelationLikeCpp::Enemy => is_hostile(),
        TargetCheckRelationLikeCpp::Ally => is_friendly(candidate_guid == caster_guid),
        TargetCheckRelationLikeCpp::Party => in_same_party(),
        TargetCheckRelationLikeCpp::Raid => in_same_raid(),
        TargetCheckRelationLikeCpp::RaidClass => {
            in_same_raid()
                && primary_target_class.is_none_or(|cls| candidate_unit.data().class_id == cls)
        }
        TargetCheckRelationLikeCpp::Entry => candidate_guid != caster_guid,
    }
}

/// Resolve multi-target unit lists for every area, cone, or chain effect on `spell_info`
/// (`Spell::SelectSpellTargets`, `Spell.cpp:962-965, 1287-1469, 1815-1847`).
#[allow(clippy::too_many_arguments)]
pub(super) fn resolve_multi_target_spell_unit_targets_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    spell_info: &wow_data::SpellInfo,
    spell_id: i32,
    spell_difficulty_id: u8,
    caster_guid: ObjectGuid,
    primary_target_guid: ObjectGuid,
    target_data: &SpellTargetData,
    effect_target_data: &[(u32, SpellTargetData)],
) -> ResolvedMultiTargetsLikeCpp {
    let mut classifications = Vec::new();
    for effect in spell_info.effects().iter().filter(|e| e.effect != 0) {
        if let Some((kind, radius_slot_b)) = classify_effect_multi_target_like_cpp(effect) {
            classifications.push((effect, kind, radius_slot_b));
        }
    }
    if classifications.is_empty() {
        return ResolvedMultiTargetsLikeCpp::default();
    }

    let (
        attributes_arr,
        dmg_class,
        restrictions,
        spell_store,
        radius_store,
        faction_templates,
        group_members,
    ) = {
        let hub = host.hub_ref();
        let difficulties = hub.catalogs.difficulty_store().map(AsRef::as_ref);
        let spell_store = hub.catalogs.spell_store().cloned();
        let attrs = spell_store
            .as_deref()
            .and_then(|s| {
                s.misc_attributes_for_difficulty_like_cpp(
                    spell_id,
                    spell_difficulty_id,
                    difficulties,
                )
            })
            .unwrap_or([0; 15]);
        let dmg_class = spell_store.as_deref().and_then(|s| {
            s.spell_dmg_class_for_difficulty_like_cpp(spell_id, spell_difficulty_id, difficulties)
        });
        let mut diff_chain = vec![u32::from(spell_difficulty_id)];
        if spell_difficulty_id != 0 {
            if let Some(fallback) = difficulties
                .and_then(|d| d.get(u32::from(spell_difficulty_id)))
                .map(|d| u32::from(d.fallback_difficulty_id))
                && !diff_chain.contains(&fallback)
            {
                diff_chain.push(fallback);
            }
            if !diff_chain.contains(&0) {
                diff_chain.push(0);
            }
        }
        let restrictions = u32::try_from(spell_id).ok().and_then(|sid| {
            hub.catalogs
                .spell_catalogs
                .spell_target_restrictions_store()
                .and_then(|store| store.resolved_for_difficulty_chain_like_cpp(sid, diff_chain))
                .cloned()
        });
        let radius_store = hub.catalogs.spell_catalogs.spell_radius_store.clone();
        let faction_templates = hub.catalogs.faction_template_store().cloned();
        let group_members = host.resolved_group_guid_like_cpp().and_then(|gg| {
            hub.core
                .xp_gain_access_like_cpp(hub.catalogs, hub.config)
                .group_members_for_player_like_cpp(gg, caster_guid)
        });
        (
            attrs,
            dmg_class,
            restrictions,
            spell_store,
            radius_store,
            faction_templates,
            group_members,
        )
    };

    let ignore_los = attributes_arr[2] & attributes::SPELL_ATTR2_IGNORE_LINE_OF_SIGHT != 0;
    let chain_from_caster = attributes_arr[2] & attributes::SPELL_ATTR2_CHAIN_FROM_CASTER != 0;
    let melee_chain_front_only =
        attributes_arr[5] & attributes::SPELL_ATTR5_MELEE_CHAIN_TARGETING != 0;
    let max_targets = restrictions
        .as_ref()
        .map_or(0usize, |r| usize::from(r.max_targets));
    let max_target_level = restrictions.as_ref().map_or(0u32, |r| r.max_target_level);
    let cone_degrees_db2 = restrictions.as_ref().map_or(0.0_f32, |r| r.cone_degrees);

    let core = host.core();
    let Some(handle) = core.player_handle_like_cpp else {
        return ResolvedMultiTargetsLikeCpp::default();
    };
    let Some(manager) = core
        .canonical_map_manager
        .as_ref()
        .and_then(|m| m.lock().ok())
    else {
        return ResolvedMultiTargetsLikeCpp::default();
    };
    let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
        manager.player_residence_like_cpp(handle)
    else {
        return ResolvedMultiTargetsLikeCpp::default();
    };
    let Some(map) = manager
        .find_map(key.map_id, key.instance_id)
        .map(|e| e.map())
    else {
        return ResolvedMultiTargetsLikeCpp::default();
    };
    let (caster_unit, caster_player) = if caster_guid.is_player() {
        match map.get_typed_player(caster_guid) {
            Some(p) => (p.unit(), Some(p)),
            None => return ResolvedMultiTargetsLikeCpp::default(),
        }
    } else if caster_guid.is_creature_or_vehicle() {
        match map.get_typed_creature(caster_guid) {
            Some(c) => (c.unit(), None),
            None => return ResolvedMultiTargetsLikeCpp::default(),
        }
    } else {
        return ResolvedMultiTargetsLikeCpp::default();
    };
    let caster_world = caster_unit.world();
    let caster_pos = caster_world.position();
    let primary_unit_pos = lookup_unit_on_map(map, primary_target_guid)
        .map(|(u, _)| (u.world().position(), u.data().class_id));

    let los_ok = |from_pos: Position, target_unit: &Unit| -> bool {
        if ignore_los {
            return true;
        }
        let target_pos = target_unit.world().position();
        let map_los = caster_world.is_within_los_in_map(
            target_unit.world(),
            map,
            LineOfSightOptions::default(),
        );
        let terrain_los = core.live_terrain.as_ref().is_none_or(|terrain| {
            terrain.is_within_los_between_positions_like_cpp(key.map_id, from_pos, target_pos)
        });
        map_los && terrain_los
    };

    let mut result = ResolvedMultiTargetsLikeCpp {
        by_effect: Vec::new(),
        has_multi_target_effects: true,
        hit_targets: Vec::new(),
    };
    let mut seen_hit = HashSet::new();

    for (effect, kind, radius_slot_b) in classifications {
        let eff_td = effect_target_data
            .iter()
            .find(|(idx, _)| *idx == effect.effect_index)
            .map(|(_, td)| td)
            .unwrap_or(target_data);
        let r_idx = if radius_slot_b {
            spell_store
                .as_deref()
                .map_or(0, |s| {
                    s.effect_radius_index_2_like_cpp(
                        spell_id,
                        spell_difficulty_id,
                        effect.effect_index,
                    )
                })
                .max(effect.effect_radius_index_1)
        } else {
            effect.effect_radius_index_1
        };
        let resolved_radius =
            wow_data::spell_effect_radius_like_cpp(r_idx, radius_store.as_deref());
        let radius = if resolved_radius > 0.0 {
            resolved_radius
        } else {
            10.0
        };

        let mut resolved_targets: Vec<ResolvedEffectUnitTargetLikeCpp> = Vec::new();
        match kind {
            MultiTargetSelectionKindLikeCpp::Area {
                reference,
                relation,
                furthest_first,
            } => {
                let center = match reference {
                    AreaReferenceLikeCpp::Caster => caster_pos,
                    AreaReferenceLikeCpp::Src => eff_td
                        .src_location
                        .as_ref()
                        .map_or(caster_pos, |loc| loc.position),
                    AreaReferenceLikeCpp::Dest => eff_td
                        .dst_location
                        .as_ref()
                        .or(target_data.dst_location.as_ref())
                        .map(|loc| loc.position)
                        .or_else(|| primary_unit_pos.map(|(p, _)| p))
                        .unwrap_or(caster_pos),
                    AreaReferenceLikeCpp::Target => primary_unit_pos.map_or(caster_pos, |(p, _)| p),
                };
                // C++ `TARGET_UNIT_TARGET_ALLY_OR_RAID` (118): if target is not in caster's
                // raid, only affect the explicit target.
                if (effect.implicit_target_1 == tgt::TARGET_UNIT_TARGET_ALLY_OR_RAID
                    || effect.implicit_target_2 == tgt::TARGET_UNIT_TARGET_ALLY_OR_RAID)
                    && !primary_target_guid.is_empty()
                    && let Some((tu, tp)) = lookup_unit_on_map(map, primary_target_guid)
                    && !unit_matches_target_relation_like_cpp(
                        caster_guid,
                        caster_unit,
                        caster_player,
                        None,
                        primary_target_guid,
                        tu,
                        tp,
                        TargetCheckRelationLikeCpp::Raid,
                        group_members.as_deref(),
                        faction_templates.as_deref(),
                    )
                {
                    resolved_targets.push(ResolvedEffectUnitTargetLikeCpp {
                        guid: primary_target_guid,
                        chain_multiplier: 1.0,
                    });
                } else {
                    let mut candidates: Vec<(ObjectGuid, f32)> = Vec::new();
                    for cand_guid in map.collect_alive_units_in_radius_like_cpp(center, radius) {
                        let Some((cand_unit, cand_player)) = lookup_unit_on_map(map, cand_guid)
                        else {
                            continue;
                        };
                        if !cand_unit.world().in_same_phase(caster_world) {
                            continue;
                        }
                        if max_target_level > 0
                            && (cand_unit.data().level.max(0) as u32) > max_target_level
                        {
                            continue;
                        }
                        let pos = cand_unit.world().position();
                        let reach = cand_unit.data().bounding_radius.max(0.0);
                        let dx = pos.x - center.x;
                        let dy = pos.y - center.y;
                        let dist2d = (dx * dx + dy * dy).sqrt();
                        if dist2d > radius + reach || (pos.z - center.z).abs() > radius + reach {
                            continue;
                        }
                        if !unit_matches_target_relation_like_cpp(
                            caster_guid,
                            caster_unit,
                            caster_player,
                            primary_unit_pos.map(|(_, cls)| cls),
                            cand_guid,
                            cand_unit,
                            cand_player,
                            relation,
                            group_members.as_deref(),
                            faction_templates.as_deref(),
                        ) {
                            continue;
                        }
                        if !los_ok(center, cand_unit) {
                            continue;
                        }
                        candidates.push((cand_guid, dist2d));
                    }
                    if furthest_first {
                        candidates.sort_by(|a, b| {
                            b.1.total_cmp(&a.1)
                                .then_with(|| a.0.to_raw_bytes().cmp(&b.0.to_raw_bytes()))
                        });
                    }
                    if max_targets > 0 && candidates.len() > max_targets {
                        candidates.truncate(max_targets);
                    }
                    for (guid, _) in candidates {
                        resolved_targets.push(ResolvedEffectUnitTargetLikeCpp {
                            guid,
                            chain_multiplier: 1.0,
                        });
                    }
                }
            }
            MultiTargetSelectionKindLikeCpp::Cone {
                to_dest,
                default_180,
                relation,
            } => {
                let mut cone_src = caster_pos;
                if to_dest
                    && let Some(dst) = eff_td
                        .dst_location
                        .as_ref()
                        .or(target_data.dst_location.as_ref())
                        .map(|loc| loc.position)
                    && cone_src.distance_2d(&dst) > 0.1
                {
                    cone_src.orientation = cone_src.angle_to(&dst);
                }
                let cone_deg = if cone_degrees_db2 != 0.0 {
                    cone_degrees_db2
                } else if default_180 {
                    180.0
                } else {
                    90.0
                };
                let cone_rad = cone_deg.abs().to_radians();
                let front_cone = cone_deg >= 0.0;
                let mut candidates: Vec<ObjectGuid> = Vec::new();
                for cand_guid in map.collect_alive_units_in_radius_like_cpp(caster_pos, radius) {
                    if cand_guid == caster_guid {
                        continue;
                    }
                    let Some((cand_unit, cand_player)) = lookup_unit_on_map(map, cand_guid) else {
                        continue;
                    };
                    if !cand_unit.world().in_same_phase(caster_world) {
                        continue;
                    }
                    if max_target_level > 0
                        && (cand_unit.data().level.max(0) as u32) > max_target_level
                    {
                        continue;
                    }
                    let pos = cand_unit.world().position();
                    let reach = cand_unit.data().bounding_radius.max(0.0);
                    let dist2d = cone_src.distance_2d(&pos);
                    if dist2d > radius + reach || (pos.z - cone_src.z).abs() > radius + reach {
                        continue;
                    }
                    let boundary_overlap =
                        dist2d <= caster_unit.data().bounding_radius.max(0.0) + reach;
                    if !boundary_overlap && cone_src.has_in_arc(&pos, cone_rad) != front_cone {
                        continue;
                    }
                    if !unit_matches_target_relation_like_cpp(
                        caster_guid,
                        caster_unit,
                        caster_player,
                        primary_unit_pos.map(|(_, cls)| cls),
                        cand_guid,
                        cand_unit,
                        cand_player,
                        relation,
                        group_members.as_deref(),
                        faction_templates.as_deref(),
                    ) {
                        continue;
                    }
                    if !los_ok(caster_pos, cand_unit) {
                        continue;
                    }
                    candidates.push(cand_guid);
                }
                if max_targets > 0 && candidates.len() > max_targets {
                    candidates.truncate(max_targets);
                }
                for guid in candidates {
                    resolved_targets.push(ResolvedEffectUnitTargetLikeCpp {
                        guid,
                        chain_multiplier: 1.0,
                    });
                }
            }
            MultiTargetSelectionKindLikeCpp::Chain {
                is_chain_heal,
                relation,
            } => {
                let jump_radius = match dmg_class {
                    Some(crate::spell_crit_and_resist::SPELL_DAMAGE_CLASS_RANGED_LIKE_CPP) => 7.5,
                    Some(crate::spell_crit_and_resist::SPELL_DAMAGE_CLASS_MELEE_LIKE_CPP) => 5.0,
                    _ if is_chain_heal => 12.5,
                    _ => 10.0,
                };
                let max_chain = usize::try_from(effect.chain_targets.max(1)).unwrap_or(1);
                let amplitude = spell_store.as_deref().map_or(0.0, |s| {
                    s.effect_chain_amplitude_like_cpp(
                        spell_id,
                        spell_difficulty_id,
                        effect.effect_index,
                    )
                });
                let step_mult = if amplitude > 0.0 { amplitude } else { 1.0 };

                let mut chosen: Vec<ObjectGuid> = Vec::new();
                if !primary_target_guid.is_empty()
                    && lookup_unit_on_map(map, primary_target_guid).is_some()
                {
                    chosen.push(primary_target_guid);
                }
                if let Some(&first_guid) = chosen.first() {
                    let mut source_pos = if chain_from_caster {
                        caster_pos
                    } else {
                        lookup_unit_on_map(map, first_guid)
                            .map_or(caster_pos, |(u, _)| u.world().position())
                    };
                    let search_radius = jump_radius * (max_chain as f32);
                    let mut pool: Vec<(ObjectGuid, Position, u64)> = Vec::new();
                    for cand_guid in
                        map.collect_alive_units_in_radius_like_cpp(source_pos, search_radius)
                    {
                        if cand_guid == first_guid {
                            continue;
                        }
                        let Some((cand_unit, cand_player)) = lookup_unit_on_map(map, cand_guid)
                        else {
                            continue;
                        };
                        if !cand_unit.world().in_same_phase(caster_world) {
                            continue;
                        }
                        let pos = cand_unit.world().position();
                        if melee_chain_front_only && !caster_pos.has_in_arc(&pos, PI) {
                            continue;
                        }
                        if !unit_matches_target_relation_like_cpp(
                            caster_guid,
                            caster_unit,
                            caster_player,
                            primary_unit_pos.map(|(_, cls)| cls),
                            cand_guid,
                            cand_unit,
                            cand_player,
                            relation,
                            group_members.as_deref(),
                            faction_templates.as_deref(),
                        ) {
                            continue;
                        }
                        let deficit = cand_unit
                            .data()
                            .max_health
                            .saturating_sub(cand_unit.data().health);
                        pool.push((cand_guid, pos, deficit));
                    }

                    while chosen.len() < max_chain {
                        let next_idx = if is_chain_heal {
                            pool.iter()
                                .enumerate()
                                .filter(|(_, (g, pos, _))| {
                                    source_pos.distance(pos) <= jump_radius
                                        && lookup_unit_on_map(map, *g)
                                            .is_some_and(|(u, _)| los_ok(source_pos, u))
                                })
                                .max_by(|(_, a), (_, b)| {
                                    a.2.cmp(&b.2)
                                        .then_with(|| b.0.to_raw_bytes().cmp(&a.0.to_raw_bytes()))
                                })
                                .map(|(i, _)| i)
                        } else {
                            pool.iter()
                                .enumerate()
                                .filter(|(_, (g, pos, _))| {
                                    source_pos.distance(pos) <= jump_radius
                                        && lookup_unit_on_map(map, *g)
                                            .is_some_and(|(u, _)| los_ok(source_pos, u))
                                })
                                .min_by(|(_, a), (_, b)| {
                                    source_pos
                                        .distance(&a.1)
                                        .total_cmp(&source_pos.distance(&b.1))
                                        .then_with(|| a.0.to_raw_bytes().cmp(&b.0.to_raw_bytes()))
                                })
                                .map(|(i, _)| i)
                        };
                        let Some(idx) = next_idx else {
                            break;
                        };
                        let (next_guid, next_pos, _) = pool.remove(idx);
                        chosen.push(next_guid);
                        if !chain_from_caster {
                            source_pos = next_pos;
                        }
                    }
                }
                let mut mult = 1.0_f32;
                for guid in chosen {
                    resolved_targets.push(ResolvedEffectUnitTargetLikeCpp {
                        guid,
                        chain_multiplier: mult,
                    });
                    mult *= step_mult;
                }
            }
        }

        for entry in &resolved_targets {
            if seen_hit.insert(entry.guid) {
                result.hit_targets.push(entry.guid);
            }
        }
        result
            .by_effect
            .push((effect.effect_index, resolved_targets));
    }

    result
}

fn lookup_unit_on_map<'a>(
    map: &'a wow_map::Map,
    guid: ObjectGuid,
) -> Option<(&'a Unit, Option<&'a Player>)> {
    if guid.is_player() {
        map.get_typed_player(guid).map(|p| (p.unit(), Some(p)))
    } else if guid.is_creature_or_vehicle() {
        map.get_typed_creature(guid).map(|c| (c.unit(), None))
    } else if guid.is_pet() {
        map.get_typed_pet(guid).map(|p| (p.creature().unit(), None))
    } else {
        None
    }
}
