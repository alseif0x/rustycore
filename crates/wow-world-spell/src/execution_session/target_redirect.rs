// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ 3.4.3 explicit spell target redirection (`Spell.cpp:707-734`,
//! `Object.cpp:3251-3286` `SPELL_AURA_SPELL_MAGNET = 96`,
//! `Unit.cpp:6363-6378` `SPELL_AURA_INTERCEPT_MELEE_RANGED_ATTACKS = 111`).

use std::time::Instant;
use wow_constants::unit::{UnitFlags, UnitState};
use wow_core::{ObjectGuid, Position};
use wow_data::progression_rewards::FactionTemplateStore;
use wow_data::spell::{attributes as sa, aura_types, resolve_spell_aura_options_entry};
use wow_data::{DifficultyStore, SpellAuraOptionsStore, SpellInfo};
use wow_entities::{
    AppliedAuraRef, AuraPersistenceMetadata, AuraRef, LineOfSightOptions, Player,
    PlayerDuelStateLikeCpp, Unit,
};
use wow_packet::ServerPacket;
use wow_packet::packets::misc::{AuraDataInfoLikeCpp, AuraInfoLikeCpp, AuraUpdate};
use wow_packet::packets::spell::SpellTargetData;

use super::SpellExecutionHostLikeCpp;
use crate::aura_session::{
    build_aura_update_for_dispel_mutations_like_cpp, units_are_friendly_like_cpp,
};
use crate::spell_crit_and_resist::{
    SPELL_DAMAGE_CLASS_MAGIC_LIKE_CPP as DMG_MAGIC, SPELL_DAMAGE_CLASS_MELEE_LIKE_CPP as DMG_MELEE,
    SPELL_DAMAGE_CLASS_NONE_LIKE_CPP as DMG_NONE, SPELL_DAMAGE_CLASS_RANGED_LIKE_CPP as DMG_RANGED,
};

pub const SPELL_ATTR1_NO_REDIRECTION_LIKE_CPP: u32 = 0x0000_0008;
pub const AURA_REMOVE_BY_EXPIRE_LIKE_CPP: u8 = 5;
pub const TARGET_FLAG_UNIT_LIKE_CPP: u32 = 0x0000_0002;
pub const TARGET_FLAG_UNIT_ENEMY_LIKE_CPP: u32 = 0x0000_0080;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpellRedirectKindLikeCpp {
    MagicSpellMagnet,
    MeleeOrRangedIntercept,
}

/// Queued `SMSG_AURA_UPDATE` returned for delivery strictly outside `MapManager`.
pub struct RedirectAuraUpdateLikeCpp {
    pub unit_guid: ObjectGuid,
    pub unit_position: Position,
    pub removed_slot: Option<u8>,
    pub packet: AuraUpdate,
}

pub struct SpellRedirectOutcomeLikeCpp {
    pub kind: SpellRedirectKindLikeCpp,
    pub original_target_guid: ObjectGuid,
    pub redirected_target_guid: ObjectGuid,
    pub aura_spell_id: i32,
    pub aura_slot: u8,
    pub charge_consumed: bool,
    pub aura_removed: bool,
    pub aura_updates: Vec<RedirectAuraUpdateLikeCpp>,
}

/// C++ `WorldObject::GetMagicHitRedirectTarget` (`Object.cpp:3254`) attribute gate.
#[must_use]
pub const fn magic_spell_allows_redirection_like_cpp(attrs: &[u32; 15]) -> bool {
    (attrs[0] & (sa::SPELL_ATTR0_IS_ABILITY | sa::SPELL_ATTR0_NO_IMMUNITIES)) == 0
        && (attrs[1] & SPELL_ATTR1_NO_REDIRECTION_LIKE_CPP) == 0
}

/// C++ `SpellInfo::GetExplicitTargetMask()` (`SpellInfo.cpp:137-219, 4477-4506`).
#[must_use]
pub fn explicit_target_mask_for_spell_like_cpp(spell_info: &SpellInfo, restrictions: u32) -> u32 {
    let (mut mask, mut has_any) = (restrictions, false);
    for eff in spell_info.effects().iter().filter(|e| e.effect != 0) {
        for tgt in [eff.implicit_target_1, eff.implicit_target_2] {
            has_any |= tgt != 0;
            mask |= match tgt {
                6 | 53 => TARGET_FLAG_UNIT_ENEMY_LIKE_CPP,
                25 | 61 | 63..=71 | 74 | 75 | 90 | 113 => TARGET_FLAG_UNIT_LIKE_CPP,
                _ => 0,
            };
        }
    }
    if mask == 0 && !has_any && !wow_data::represented_spell_is_positive_like_cpp(spell_info) {
        mask |= TARGET_FLAG_UNIT_LIKE_CPP;
    }
    mask
}

fn lookup_unit<'a>(m: &'a wow_map::Map, g: ObjectGuid) -> Option<(&'a Unit, Option<&'a Player>)> {
    if g.is_player() {
        m.get_typed_player(g).map(|p| (p.unit(), Some(p)))
    } else if g.is_creature_or_vehicle() {
        m.get_typed_creature(g).map(|c| (c.unit(), None))
    } else if g.is_pet() {
        m.get_typed_pet(g).map(|p| (p.creature().unit(), None))
    } else {
        None
    }
}

fn lookup_unit_mut(m: &mut wow_map::Map, g: ObjectGuid) -> Option<&mut Unit> {
    if g.is_player() {
        m.get_typed_player_mut(g).map(Player::unit_mut)
    } else if g.is_creature_or_vehicle() {
        m.get_typed_creature_mut(g).map(|c| c.unit_mut())
    } else if g.is_pet() {
        m.get_typed_pet_mut(g).map(|p| p.creature_mut().unit_mut())
    } else {
        None
    }
}

fn affecting_player<'a>(
    m: &'a wow_map::Map,
    g: ObjectGuid,
    u: &Unit,
) -> Option<(ObjectGuid, &'a Player)> {
    if g.is_player() {
        return m.get_typed_player(g).map(|p| (g, p));
    }
    let owner = if !u.data().summoned_by.is_empty() {
        u.data().summoned_by
    } else {
        u.data().created_by
    };
    owner
        .is_player()
        .then(|| m.get_typed_player(owner).map(|p| (owner, p)))
        .flatten()
}

fn units_are_friendly(
    m: &wow_map::Map,
    ag: ObjectGuid,
    au: &Unit,
    bg: ObjectGuid,
    bu: &Unit,
    factions: Option<&FactionTemplateStore>,
) -> bool {
    if ag == bg {
        return true;
    }
    if let (Some((apg, ap)), Some((bpg, bp))) =
        (affecting_player(m, ag, au), affecting_player(m, bg, bu))
        && ap
            .duel_info_like_cpp()
            .is_some_and(|d| d.state == PlayerDuelStateLikeCpp::InProgress && d.opponent == bpg)
        && bp
            .duel_info_like_cpp()
            .is_some_and(|d| d.state == PlayerDuelStateLikeCpp::InProgress && d.opponent == apg)
    {
        return false;
    }
    units_are_friendly_like_cpp(
        bg,
        ag,
        bu.data().faction_template.max(0) as u32,
        au.data().faction_template.max(0) as u32,
        factions,
    )
}

#[allow(clippy::too_many_arguments)]
fn is_valid_redirect_target(
    m: &wow_map::Map,
    cg: ObjectGuid,
    cu: &Unit,
    mg: ObjectGuid,
    mu: &Unit,
    mp: Option<&Player>,
    a: &[u32; 15],
    is_melee: bool,
    factions: Option<&FactionTemplateStore>,
) -> bool {
    let (mf, cf) = (mu.unit_flags_like_cpp(), cu.unit_flags_like_cpp());
    let c_pc = cg.is_player()
        || cf.contains(UnitFlags::PLAYER_CONTROLLED)
        || affecting_player(m, cg, cu).is_some();
    let m_pc = mg.is_player()
        || mf.contains(UnitFlags::PLAYER_CONTROLLED)
        || affecting_player(m, mg, mu).is_some();
    if !mu.world().object().is_in_world()
        || ((a[2] & sa::SPELL_ATTR2_ALLOW_DEAD_TARGET) == 0 && !mu.is_alive())
        || ((a[6] & 0x2000/* IGNORE_PHASE_SHIFT */) == 0 && !mu.world().in_same_phase(cu.world()))
        || mp.is_some_and(Player::is_game_master_like_cpp)
        || mu.has_unit_state(UnitState::IN_FLIGHT.bits())
        || mf.intersects(
            UnitFlags::NON_ATTACKABLE
                | UnitFlags::NOT_ATTACKABLE_1
                | UnitFlags::ON_TAXI
                | UnitFlags::UNINTERACTIBLE,
        )
        || ((a[6] & 0x0100_0000/* CAN_TARGET_UNTARGETABLE */) == 0
            && mf.contains(UnitFlags::NON_ATTACKABLE_2))
        || (!c_pc && mf.contains(UnitFlags::IMMUNE_TO_NPC))
        || (!m_pc && cf.contains(UnitFlags::IMMUNE_TO_NPC))
        || ((a[8] & 0x8000_0000/* ATTACK_IGNORE_IMMUNE_TO_PC */) == 0
            && ((c_pc && mf.contains(UnitFlags::IMMUNE_TO_PC))
                || (m_pc && cf.contains(UnitFlags::IMMUNE_TO_PC))))
        || (is_melee
            && ((!mg.is_player()
                && ((a[3] & 0x100/* ONLY_ON_PLAYER */) != 0
                    || ((a[5] & 0x100/* NOT_ON_PC_NPC */) != 0 && m_pc)))
                || (mg.is_player() && (a[5] & 0x80/* NOT_ON_PLAYER */) != 0)))
    {
        return false;
    }
    if !c_pc
        && !m_pc
        && let Some(s) = factions
        && let (Some(c), Some(t)) = (
            s.get(cu.data().faction_template.max(0) as u32),
            s.get(mu.data().faction_template.max(0) as u32),
        )
    {
        return c.is_hostile_to_like_cpp(t) || t.is_hostile_to_like_cpp(c);
    }
    !units_are_friendly(m, cg, cu, mg, mu, factions)
}

fn remove_aura_slot(
    unit: &mut Unit,
    unit_guid: ObjectGuid,
    spell_id: u32,
    caster_guid: ObjectGuid,
    slot: u8,
) -> RedirectAuraUpdateLikeCpp {
    let unit_position = unit.world().position();
    let auras = &mut unit.subsystems_mut().auras;
    let refs: Vec<AppliedAuraRef> = auras
        .applied_auras
        .iter()
        .copied()
        .filter(|a| a.spell_id == spell_id && a.caster_guid == caster_guid && a.slot == slot)
        .collect();
    for r in refs {
        let _ = auras.unapply_aura(r, AURA_REMOVE_BY_EXPIRE_LIKE_CPP);
    }
    let _ = (
        auras.remove_owned_by_aura_ref_like_cpp(AuraRef::new(spell_id, caster_guid)),
        auras.remove_runtime_application_like_cpp(slot),
        auras.clear_visible(slot),
    );
    RedirectAuraUpdateLikeCpp {
        unit_guid,
        unit_position,
        removed_slot: Some(slot),
        packet: AuraUpdate {
            unit_guid,
            update_all: false,
            auras: vec![AuraInfoLikeCpp {
                slot,
                aura_data: None,
            }],
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn consume_redirect_charge(
    unit: &mut Unit,
    unit_guid: ObjectGuid,
    spell_id: u32,
    caster_guid: ObjectGuid,
    slot: u8,
    aura_options: Option<&SpellAuraOptionsStore>,
    diffs: Option<&DifficultyStore>,
    now: Instant,
) -> (bool, bool, Option<RedirectAuraUpdateLikeCpp>) {
    let (unit_position, aura_ref) = (unit.world().position(), AuraRef::new(spell_id, caster_guid));
    let current = {
        let auras = &unit.subsystems().auras;
        let diff = auras
            .runtime_application_like_cpp(slot)
            .map_or(0, |a| a.difficulty_id);
        if let Some(p) = auras.aura_proc_state_like_cpp(slot) {
            if p.using_charges { p.remain_charges } else { 0 }
        } else if let Some(m) = auras
            .aura_persistence_metadata(slot)
            .filter(|m| m.charges > 0)
        {
            m.charges
        } else if let Some(s) = auras
            .loaded_aura_state_like_cpp(aura_ref)
            .filter(|s| s.charges > 0)
        {
            s.charges
        } else if let Some(opts) = aura_options {
            resolve_spell_aura_options_entry(opts, spell_id, diff, diffs)
                .ok()
                .flatten()
                .map_or(0, |e| e.proc_charges.clamp(0, i32::from(u8::MAX)) as u8)
        } else {
            1
        }
    };
    if current == 0 {
        return (false, false, None);
    }
    let next = current.saturating_sub(1);
    if next == 0 {
        return (
            true,
            true,
            Some(remove_aura_slot(
                unit,
                unit_guid,
                spell_id,
                caster_guid,
                slot,
            )),
        );
    }
    let auras = &mut unit.subsystems_mut().auras;
    let p = auras.aura_proc_state_mut_or_init_like_cpp(slot, current, now);
    (p.using_charges, p.remain_charges) = (true, next);
    let packet = if let Some(app) = auras.runtime_application_like_cpp(slot).cloned() {
        let mut meta =
            auras
                .aura_persistence_metadata(slot)
                .cloned()
                .unwrap_or(AuraPersistenceMetadata {
                    item_guid: ObjectGuid::EMPTY,
                    cast_item_id: 0,
                    cast_item_level: 0,
                    recalculate_mask: 0,
                    charges: next,
                    base_amounts: Vec::new(),
                });
        meta.charges = next;
        let _ = auras.set_aura_persistence_metadata(slot, meta);
        build_aura_update_for_dispel_mutations_like_cpp(
            unit_guid,
            &[],
            &[(slot, app, Some(next))],
            now,
        )
    } else {
        if let Some(loaded) = auras.loaded_aura_states_like_cpp.get_mut(&aura_ref) {
            loaded.charges = next;
        }
        let (prov, loaded) = (
            auras.aura_cast_provenance_like_cpp(slot),
            auras.loaded_aura_state_like_cpp(aura_ref),
        );
        Some(AuraUpdate {
            unit_guid,
            update_all: false,
            auras: vec![AuraInfoLikeCpp {
                slot,
                aura_data: Some(AuraDataInfoLikeCpp {
                    cast_id: prov.cast_id,
                    spell_id: spell_id as i32,
                    spell_visual_id: prov.spell_visual_id,
                    flags: auras
                        .visible_aura_applications_like_cpp
                        .get(&slot)
                        .map_or(0, |v| v.flags as u16),
                    active_flags: 1,
                    caster_guid,
                    cast_level: u16::from(prov.caster_level.unwrap_or(1)),
                    applications: next,
                    duration_ms: loaded
                        .filter(|s| s.max_duration_ms >= 0)
                        .map(|s| s.max_duration_ms),
                    remaining_ms: loaded.filter(|s| s.duration_ms >= 0).map(|s| s.duration_ms),
                    points: Vec::new(),
                }),
            }],
        })
    };
    (
        true,
        false,
        packet.map(|packet| RedirectAuraUpdateLikeCpp {
            unit_guid,
            unit_position,
            removed_slot: None,
            packet,
        }),
    )
}

/// Pure map-level `Spell::SelectExplicitTargets` (`Spell.cpp:707-734`),
/// `GetMagicHitRedirectTarget` (`Object.cpp:3251-3286`), and `GetMeleeHitRedirectTarget` (`Unit.cpp:6363-6378`).
/// `los_check` evaluates C++ `magnet->IsWithinLOSInMap(caster)` (`Unit.cpp:6369`).
#[allow(clippy::too_many_arguments)]
pub fn resolve_magic_or_melee_spell_redirect_on_map_like_cpp(
    map: &mut wow_map::Map,
    caster_guid: ObjectGuid,
    original_target_guid: ObjectGuid,
    dmg_class: i8,
    explicit_target_mask: u32,
    attributes: &[u32; 15],
    faction_templates: Option<&FactionTemplateStore>,
    aura_options: Option<&SpellAuraOptionsStore>,
    difficulties: Option<&DifficultyStore>,
    los_check: impl Fn(&wow_map::Map, &Unit, &Unit) -> bool,
) -> Option<SpellRedirectOutcomeLikeCpp> {
    if caster_guid.is_empty()
        || original_target_guid.is_empty()
        || caster_guid == original_target_guid
    {
        return None;
    }
    let (kind, aura_type) = match dmg_class {
        DMG_MAGIC if magic_spell_allows_redirection_like_cpp(attributes) => (
            SpellRedirectKindLikeCpp::MagicSpellMagnet,
            aura_types::SPELL_AURA_SPELL_MAGNET,
        ),
        DMG_MELEE | DMG_RANGED => (
            SpellRedirectKindLikeCpp::MeleeOrRangedIntercept,
            aura_types::SPELL_AURA_INTERCEPT_MELEE_RANGED_ATTACKS,
        ),
        _ => return None,
    };
    let is_melee = kind == SpellRedirectKindLikeCpp::MeleeOrRangedIntercept;
    let (aura_slot, spell_id_u32, magnet_guid) = {
        let ((cu, _), (vu, _)) = (
            lookup_unit(map, caster_guid)?,
            lookup_unit(map, original_target_guid)?,
        );
        if (explicit_target_mask & TARGET_FLAG_UNIT_ENEMY_LIKE_CPP) == 0
            && ((explicit_target_mask & TARGET_FLAG_UNIT_LIKE_CPP) == 0
                || units_are_friendly(
                    map,
                    caster_guid,
                    cu,
                    original_target_guid,
                    vu,
                    faction_templates,
                ))
        {
            return None;
        }
        let mut cands: Vec<_> = vu
            .subsystems()
            .auras
            .applied_aura_types
            .get(&aura_type)?
            .iter()
            .map(|a| (a.slot, a.spell_id, a.caster_guid))
            .collect();
        cands.sort_unstable_by_key(|&(slot, sid, cg)| (slot, sid, cg.to_raw_bytes()));
        cands.dedup();
        cands.into_iter().find(|&(_, _, mg)| {
            !mg.is_empty()
                && mg != original_target_guid
                && mg != caster_guid
                && lookup_unit(map, mg).is_some_and(|(mu, mp)| {
                    is_valid_redirect_target(
                        map,
                        caster_guid,
                        cu,
                        mg,
                        mu,
                        mp,
                        attributes,
                        is_melee,
                        faction_templates,
                    ) && (!is_melee || los_check(map, mu, cu))
                })
        })?
    };
    let aura_spell_id = spell_id_u32 as i32;
    let (charge_consumed, aura_removed, primary) = consume_redirect_charge(
        lookup_unit_mut(map, original_target_guid)?,
        original_target_guid,
        spell_id_u32,
        magnet_guid,
        aura_slot,
        aura_options,
        difficulties,
        Instant::now(),
    );
    let mut aura_updates: Vec<_> = primary.into_iter().collect();
    if aura_removed && kind == SpellRedirectKindLikeCpp::MagicSpellMagnet {
        let extras = lookup_unit_mut(map, magnet_guid)
            .and_then(|u| {
                u.subsystems_mut()
                    .auras
                    .take_owned_unit_area_aura_like_cpp(aura_spell_id, magnet_guid)
            })
            .map(|o| o.applied_targets)
            .unwrap_or_default();
        for (other_guid, _) in extras
            .into_iter()
            .filter(|(g, _)| *g != original_target_guid)
        {
            if let Some(other) = lookup_unit_mut(map, other_guid)
                && let Some(s) = other
                    .subsystems()
                    .auras
                    .applied_auras
                    .iter()
                    .find(|a| a.spell_id == spell_id_u32 && a.caster_guid == magnet_guid)
                    .map(|a| a.slot)
            {
                aura_updates.push(remove_aura_slot(
                    other,
                    other_guid,
                    spell_id_u32,
                    magnet_guid,
                    s,
                ));
            }
        }
    }
    Some(SpellRedirectOutcomeLikeCpp {
        kind,
        original_target_guid,
        redirected_target_guid: magnet_guid,
        aura_spell_id,
        aura_slot,
        charge_consumed,
        aura_removed,
        aura_updates,
    })
}

/// Session-level `Spell::SelectExplicitTargets` hook; emits `SMSG_AURA_UPDATE` strictly outside `MapManager`.
#[allow(clippy::too_many_arguments)]
pub fn resolve_explicit_spell_redirect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_info: &SpellInfo,
    spell_id: i32,
    spell_difficulty_id: u8,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    target_data: &SpellTargetData,
) -> Option<SpellRedirectOutcomeLikeCpp> {
    let orig = if !target_guid.is_empty() {
        target_guid
    } else {
        target_data.unit
    };
    if caster_guid.is_empty() || orig.is_empty() || caster_guid == orig {
        return None;
    }
    let (dc, attrs, mask, factions, aura_opts, diffs) = {
        let hub = host.hub_ref();
        let (diffs, store) = (
            hub.catalogs.difficulty_store().cloned(),
            hub.catalogs.spell_store(),
        );
        let dc = store
            .and_then(|s| {
                s.spell_dmg_class_for_difficulty_like_cpp(
                    spell_id,
                    spell_difficulty_id,
                    diffs.as_deref(),
                )
            })
            .unwrap_or(DMG_NONE);
        if !matches!(dc, DMG_MAGIC | DMG_MELEE | DMG_RANGED) {
            return None;
        }
        let attrs = store
            .and_then(|s| {
                s.misc_attributes_for_difficulty_like_cpp(
                    spell_id,
                    spell_difficulty_id,
                    diffs.as_deref(),
                )
            })
            .unwrap_or([0; 15]);
        let restr = u32::try_from(spell_id)
            .ok()
            .and_then(|sid| {
                hub.catalogs
                    .spell_catalogs
                    .spell_target_restrictions_store()
                    .and_then(|r| {
                        r.resolved_for_difficulty_chain_like_cpp(
                            sid,
                            [u32::from(spell_difficulty_id), 0],
                        )
                        .map(|e| e.targets as u32)
                    })
            })
            .unwrap_or(0);
        (
            dc,
            attrs,
            explicit_target_mask_for_spell_like_cpp(spell_info, restr),
            hub.catalogs.faction_template_store().cloned(),
            hub.catalogs.spell_catalogs.spell_aura_options_store.clone(),
            diffs,
        )
    };
    let outcome = {
        let core = host.core();
        let mut mgr = core.canonical_map_manager.as_ref()?.lock().ok()?;
        let wow_map::PlayerResidenceLikeCpp::Active(key) =
            mgr.player_residence_like_cpp(core.player_handle_like_cpp?)?
        else {
            return None;
        };
        resolve_magic_or_melee_spell_redirect_on_map_like_cpp(
            mgr.find_map_mut(key.map_id, key.instance_id)?.map_mut(),
            caster_guid,
            orig,
            dc,
            mask,
            &attrs,
            factions.as_deref(),
            aura_opts.as_deref(),
            diffs.as_deref(),
            |m, mu, cu| {
                mu.world()
                    .is_within_los_in_map(cu.world(), m, LineOfSightOptions::default())
                    && core.live_terrain.as_ref().is_none_or(|t| {
                        t.is_within_los_between_positions_like_cpp(
                            key.map_id,
                            mu.world().position(),
                            cu.world().position(),
                        )
                    })
            },
        )?
    };
    tracing::debug!(spell_id, kind = ?outcome.kind, original = ?outcome.original_target_guid, redirected = ?outcome.redirected_target_guid,
        aura_spell_id = outcome.aura_spell_id, aura_slot = outcome.aura_slot, charge_consumed = outcome.charge_consumed, aura_removed = outcome.aura_removed, "Spell::SelectExplicitTargets redirect");
    for u in &outcome.aura_updates {
        if u.unit_guid.is_any_type_creature()
            && let Some(slot) = u.removed_slot
        {
            host.split_world_entities_mut()
                .0
                .remove_represented_creature_aura_slot_like_cpp(u.unit_guid, slot);
        }
        let bytes = u.packet.to_bytes();
        host.send_packet(&u.packet);
        if u.unit_guid.is_any_type_creature() {
            host.broadcast_creature_packet_to_visible_set_like_cpp(u.unit_guid, bytes);
        } else if host.player_guid() != Some(u.unit_guid) {
            host.core()
                .packet_publication_access_like_cpp()
                .broadcast_from_position_to_visible_set_and_connection_like_cpp(
                    u.unit_guid,
                    u.unit_position,
                    bytes,
                    false,
                );
        }
    }
    Some(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_constants::unit::DeathState;
    use wow_entities::{Creature, MapObjectRecord, OwnedUnitAreaAuraLikeCpp};

    fn add_unit(
        map: &mut wow_map::Map,
        id: i64,
        owner: Option<ObjectGuid>,
        faction: u32,
        x: f32,
    ) -> ObjectGuid {
        let init = |u: &mut Unit, g: ObjectGuid| {
            u.world_mut().object_mut().create(g);
            let _ = u.world_mut().set_map(1, 0);
            u.world_mut().relocate(Position::xyz(x, 0.0, 0.0));
            u.world_mut().object_mut().add_to_world();
            u.set_faction(faction);
        };
        if let Some(og) = owner {
            let (g, mut c) = (
                ObjectGuid::create_creature_like_cpp(1, 1, 5925, id),
                Creature::new(false),
            );
            init(c.unit_mut(), g);
            c.unit_mut().set_summoned_by_like_cpp(og);
            map.insert_map_object_record(MapObjectRecord::new_creature(c).unwrap())
                .unwrap();
            return g;
        }
        let (g, mut p) = (
            ObjectGuid::create_player(1, id),
            Player::new(Some(id as u64), false),
        );
        init(p.unit_mut(), g);
        map.insert_map_object_record(MapObjectRecord::new_player(p).unwrap())
            .unwrap();
        g
    }

    #[test]
    fn magic_magnet_redirects_drops_charge_and_strips_party_area_aura() {
        let mut map = wow_map::Map::new(1, 0, 0, 60_000);
        let (mage, shaman, ally) = (
            add_unit(&mut map, 10, None, 1, 0.0),
            add_unit(&mut map, 20, None, 2, 10.0),
            add_unit(&mut map, 21, None, 2, 11.0),
        );
        let totem = add_unit(&mut map, 1, Some(shaman), 2, 9.0);
        for g in [shaman, ally] {
            map.get_typed_player_mut(g)
                .unwrap()
                .unit_mut()
                .subsystems_mut()
                .auras
                .register_applied_aura_type_like_cpp(
                    AppliedAuraRef::new(8178, totem, 3, 1),
                    aura_types::SPELL_AURA_SPELL_MAGNET,
                );
        }
        map.get_typed_creature_mut(totem)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .auras
            .register_owned_unit_area_aura_like_cpp(OwnedUnitAreaAuraLikeCpp {
                spell_id: 8178,
                difficulty_id: 0,
                caster_guid: totem,
                cast_id: ObjectGuid::EMPTY,
                spell_visual_id: 0,
                duration_ms: 45_000,
                remaining_ms: Some(45_000),
                update_target_map_timer_ms: 500,
                disable_while_dead: true,
                death_persistent: false,
                effects: Vec::new(),
                applied_targets: vec![(shaman, 1), (ally, 1)],
            });
        let out = resolve_magic_or_melee_spell_redirect_on_map_like_cpp(
            &mut map,
            mage,
            shaman,
            DMG_MAGIC,
            TARGET_FLAG_UNIT_ENEMY_LIKE_CPP,
            &[0; 15],
            None,
            None,
            None,
            |_, _, _| true,
        )
        .unwrap();
        assert_eq!(
            (
                out.kind,
                out.redirected_target_guid,
                out.charge_consumed,
                out.aura_removed,
                out.aura_updates.len()
            ),
            (
                SpellRedirectKindLikeCpp::MagicSpellMagnet,
                totem,
                true,
                true,
                2
            )
        );
        assert!(
            out.aura_updates[0].packet.auras[0].aura_data.is_none()
                && !map
                    .get_typed_player(shaman)
                    .unwrap()
                    .unit()
                    .subsystems()
                    .auras
                    .has_aura_type_like_cpp(aura_types::SPELL_AURA_SPELL_MAGNET)
                && !map
                    .get_typed_player(ally)
                    .unwrap()
                    .unit()
                    .subsystems()
                    .auras
                    .has_aura_type_like_cpp(aura_types::SPELL_AURA_SPELL_MAGNET)
                && map
                    .get_typed_creature(totem)
                    .unwrap()
                    .unit()
                    .subsystems()
                    .auras
                    .owned_unit_area_auras_like_cpp()
                    .is_empty()
        );
    }

    #[test]
    fn magic_exclusions_and_multi_charge_magnet_match_cpp() {
        let mut map = wow_map::Map::new(1, 0, 0, 60_000);
        let (caster, victim) = (
            add_unit(&mut map, 30, None, 1, 0.0),
            add_unit(&mut map, 31, None, 2, 8.0),
        );
        let totem = add_unit(&mut map, 2, Some(victim), 2, 7.0);
        let auras = &mut map
            .get_typed_player_mut(victim)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .auras;
        auras.register_applied_aura_type_like_cpp(
            AppliedAuraRef::new(8178, totem, 5, 1),
            aura_types::SPELL_AURA_SPELL_MAGNET,
        );
        auras.init_aura_proc_state_like_cpp(5, 2, Instant::now());
        for [a0, a1] in [
            [sa::SPELL_ATTR0_IS_ABILITY, 0],
            [0, SPELL_ATTR1_NO_REDIRECTION_LIKE_CPP],
            [sa::SPELL_ATTR0_NO_IMMUNITIES, 0],
        ] {
            let mut full = [0u32; 15];
            (full[0], full[1]) = (a0, a1);
            assert!(
                resolve_magic_or_melee_spell_redirect_on_map_like_cpp(
                    &mut map,
                    caster,
                    victim,
                    DMG_MAGIC,
                    TARGET_FLAG_UNIT_ENEMY_LIKE_CPP,
                    &full,
                    None,
                    None,
                    None,
                    |_, _, _| true
                )
                .is_none()
            );
        }
        assert!(
            resolve_magic_or_melee_spell_redirect_on_map_like_cpp(
                &mut map,
                caster,
                victim,
                DMG_MAGIC,
                0,
                &[0; 15],
                None,
                None,
                None,
                |_, _, _| true
            )
            .is_none()
        );
        let first = resolve_magic_or_melee_spell_redirect_on_map_like_cpp(
            &mut map,
            caster,
            victim,
            DMG_MAGIC,
            TARGET_FLAG_UNIT_ENEMY_LIKE_CPP,
            &[0; 15],
            None,
            None,
            None,
            |_, _, _| true,
        )
        .unwrap();
        assert!(
            first.charge_consumed
                && !first.aura_removed
                && first.aura_updates[0].packet.auras[0]
                    .aura_data
                    .as_ref()
                    .unwrap()
                    .applications
                    == 1
        );
        let second = resolve_magic_or_melee_spell_redirect_on_map_like_cpp(
            &mut map,
            caster,
            victim,
            DMG_MAGIC,
            TARGET_FLAG_UNIT_ENEMY_LIKE_CPP,
            &[0; 15],
            None,
            None,
            None,
            |_, _, _| true,
        )
        .unwrap();
        assert!(
            second.charge_consumed
                && second.aura_removed
                && second.aura_updates[0].packet.auras[0].aura_data.is_none()
        );
    }

    #[test]
    fn melee_ranged_intervene_checks_los_phase_and_alive_like_cpp() {
        let mut map = wow_map::Map::new(1, 0, 0, 60_000);
        let (atk, vic, war) = (
            add_unit(&mut map, 40, None, 1, 0.0),
            add_unit(&mut map, 41, None, 2, 5.0),
            add_unit(&mut map, 42, None, 2, 4.0),
        );
        map.get_typed_player_mut(vic)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .auras
            .register_applied_aura_type_like_cpp(
                AppliedAuraRef::new(3411, war, 2, 1),
                aura_types::SPELL_AURA_INTERCEPT_MELEE_RANGED_ATTACKS,
            );
        assert!(
            resolve_magic_or_melee_spell_redirect_on_map_like_cpp(
                &mut map,
                atk,
                vic,
                DMG_MELEE,
                TARGET_FLAG_UNIT_ENEMY_LIKE_CPP,
                &[0; 15],
                None,
                None,
                None,
                |_, _, _| false
            )
            .is_none()
        );
        map.get_typed_player_mut(war)
            .unwrap()
            .unit_mut()
            .world_mut()
            .phase_shift_mut()
            .insert(99);
        assert!(
            resolve_magic_or_melee_spell_redirect_on_map_like_cpp(
                &mut map,
                atk,
                vic,
                DMG_RANGED,
                TARGET_FLAG_UNIT_ENEMY_LIKE_CPP,
                &[0; 15],
                None,
                None,
                None,
                |_, _, _| true
            )
            .is_none()
        );
        map.get_typed_player_mut(war)
            .unwrap()
            .unit_mut()
            .world_mut()
            .phase_shift_mut()
            .clear();
        map.get_typed_player_mut(war)
            .unwrap()
            .unit_mut()
            .set_death_state(DeathState::Dead);
        assert!(
            resolve_magic_or_melee_spell_redirect_on_map_like_cpp(
                &mut map,
                atk,
                vic,
                DMG_MELEE,
                TARGET_FLAG_UNIT_ENEMY_LIKE_CPP,
                &[0; 15],
                None,
                None,
                None,
                |_, _, _| true
            )
            .is_none()
        );
        map.get_typed_player_mut(war)
            .unwrap()
            .unit_mut()
            .set_death_state(DeathState::Alive);
        let out = resolve_magic_or_melee_spell_redirect_on_map_like_cpp(
            &mut map,
            atk,
            vic,
            DMG_RANGED,
            TARGET_FLAG_UNIT_ENEMY_LIKE_CPP,
            &[0; 15],
            None,
            None,
            None,
            |_, _, _| true,
        )
        .unwrap();
        assert_eq!(
            (
                out.kind,
                out.redirected_target_guid,
                out.charge_consumed,
                out.aura_removed
            ),
            (
                SpellRedirectKindLikeCpp::MeleeOrRangedIntercept,
                war,
                true,
                true
            )
        );
        assert!(
            !map.get_typed_player(vic)
                .unwrap()
                .unit()
                .subsystems()
                .auras
                .has_aura_type_like_cpp(aura_types::SPELL_AURA_INTERCEPT_MELEE_RANGED_ATTACKS)
        );
    }
}
