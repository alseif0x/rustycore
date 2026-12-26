// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Damage Shield (`15`), melee Intervene (`111`), and creature spell redirect (`96`/`111`).
//! C++: `Unit.cpp:1541-1593, 2189-2191, 6363-6378`, `Object.cpp:3251-3286`, `Spell.cpp:707-734`.

use std::time::Instant;
use wow_constants::{DeathState, PowerType, UnitState, unit::UnitFlags};
use wow_core::ObjectGuid;
use wow_data::spell::{attributes as attr, aura_types as at};
use wow_data::{SpellInfo, SpellStore, represented_spell_is_positive_like_cpp};
use wow_entities::{AppliedAuraRef, Unit};
use wow_map::{ManagedMapInnerLikeCpp, MapKey, MapManager};
use wow_packet::ServerPacket;
use wow_packet::packets::combat::{
    HealthUpdate, SpellDamageShield, SpellMissLog, SpellMissLogEntry,
};
use wow_packet::packets::misc::{AuraDataInfoLikeCpp, AuraInfoLikeCpp, AuraUpdate};
use wow_packet::packets::spell::{SpellCastLogData, SpellOrDamageImmunePkt};
use wow_world_core::entity_update_bridge::unit_values_update_to_update_object;
use wow_world_core::runtime_plan::{RecipientRule, RuntimeEvent, RuntimePlan};
use wow_world_core::session::CreatureAggroConfigLikeCpp;
use wow_world_entities::creature_aggro_contracts::CreatureSpellTargetHitResultLikeCpp as HitRes;
use wow_world_entities::creature_spell_publication::{
    unit_combat_log_data_for_creature_like_cpp, unit_combat_log_data_for_player_like_cpp,
};
use wow_world_spell::aura_effects as ae;

use crate::creature_movement_tick::is_creature_melee_los_clear_like_cpp;
use crate::creature_spell_effects::evaluate_smart_cast_hit_result_like_cpp;
use crate::native_player_death::{PendingMapPlayerDeath, admit_map_player_death};

/// C++ `SPELL_ATTR1_NO_REDIRECTION` (`SharedDefines.h:471`).
pub const SPELL_ATTR1_NO_REDIRECTION_LIKE_CPP: u32 = 0x0000_0008;

/// Deferred outcome of `Unit::DealMeleeDamage` damage-shield reflections (`Unit.cpp:1541-1593`).
#[derive(Debug, Default)]
pub struct DamageShieldOutcomeLikeCpp {
    pub total_reflected_damage: u32,
    pub attacker_killed: bool,
    pub pending_player_death: Option<Result<PendingMapPlayerDeath, &'static str>>,
    pub events: Vec<RuntimeEvent>,
}

/// Deferred outcome of `GetMeleeHitRedirectTarget` (`111`) or `GetMagicHitRedirectTarget` (`96`).
#[derive(Debug, Clone)]
pub struct RedirectTargetOutcomeLikeCpp {
    pub target_guid: ObjectGuid,
    pub redirected: bool,
    pub events: Vec<RuntimeEvent>,
}

type ShieldAura = (u8, i32, ObjectGuid, i32, i32);

struct ShieldDmgResult {
    original: u32,
    absorbed: u32,
    final_damage: u32,
    overkill: i32,
    log_data: Option<SpellCastLogData>,
    lethal_player: bool,
}

fn vis_event(
    source_guid: ObjectGuid,
    map_id: u16,
    inst: u32,
    packet_bytes: Vec<u8>,
) -> RuntimeEvent {
    RuntimeEvent {
        source_guid,
        recipients: RecipientRule::MapBroadcastVisible {
            map_id,
            instance_id: inst,
        },
        packet_bytes,
    }
}

fn unit_ref(map: &ManagedMapInnerLikeCpp, guid: ObjectGuid) -> Option<&Unit> {
    if guid.is_player() {
        map.get_typed_player(guid).map(wow_entities::Player::unit)
    } else {
        map.get_typed_creature(guid)
            .map(wow_entities::Creature::unit)
    }
}

fn clamp_i32(val: u32) -> i32 {
    i32::try_from(val).unwrap_or(i32::MAX)
}

fn calc_overkill(final_dmg: u32, hp_before: u64) -> i32 {
    i32::try_from(u64::from(final_dmg).saturating_sub(hp_before)).unwrap_or(i32::MAX)
}

fn collect_auras(
    unit: &Unit,
    aura_ty: i32,
    store: &SpellStore,
    diff: u8,
    cfg: &CreatureAggroConfigLikeCpp,
) -> Vec<ShieldAura> {
    let auras = &unit.subsystems().auras;
    let rt = auras.runtime_applications_like_cpp();
    let mut out: Vec<ShieldAura> =
        ae::player_aura_effects_full_by_spell_aura_type_like_cpp(rt, store, aura_ty)
            .into_iter()
            .map(|eff| {
                (
                    eff.slot,
                    eff.spell_id,
                    eff.caster_guid,
                    eff.misc_value,
                    eff.amount,
                )
            })
            .collect();
    let mut push_unique = |row: ShieldAura| {
        if !out
            .iter()
            .any(|known| known.0 == row.0 && known.1 == row.1 && known.2 == row.2)
        {
            out.push(row);
        }
    };
    if let Some(list) = auras.applied_aura_types.get(&aura_ty) {
        let mut sorted = list.clone();
        sorted.sort_by_key(|ap| (ap.slot, ap.spell_id));
        for ap in sorted {
            let sid = i32::try_from(ap.spell_id).unwrap_or(0);
            let misc = auras
                .applied_aura_misc_values
                .get(&ap)
                .copied()
                .unwrap_or(0);
            let amt = auras.applied_aura_amounts.get(&ap).copied().unwrap_or(0);
            push_unique((ap.slot, sid, ap.caster_guid, misc, amt));
        }
    }
    let diffs = cfg.difficulty_store.as_deref();
    for eff in ae::creature_aura_effects_like_cpp(&auras.applied_auras, store, diff, diffs) {
        if eff.aura_type == aura_ty {
            push_unique((
                eff.slot,
                eff.spell_id,
                eff.caster_guid,
                eff.misc_value,
                eff.amount,
            ));
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn caster_done_damage(
    map: &ManagedMapInnerLikeCpp,
    caster: ObjectGuid,
    sid: i32,
    amt: i32,
    school: u32,
    attrs: &[u32; 15],
    store: &SpellStore,
) -> u32 {
    let base = u32::try_from(amt).unwrap_or(0);
    if base == 0 || (attrs[3] & attr::SPELL_ATTR3_IGNORE_CASTER_MODIFIERS != 0) {
        return base;
    }
    let Some(caster_unit) = unit_ref(map, caster) else {
        return base;
    };
    let spell_power = if caster.is_player() {
        map.get_typed_player(caster)
            .map_or(0, |pl| pl.effective_combat_stats_like_cpp().spell_power)
    } else {
        map.get_typed_creature(caster)
            .map_or(0, |cr| cr.combat_log_stats_like_cpp().spell_power)
    };
    let auras = &caster_unit.subsystems().auras;
    let coeff = store.get(sid).map_or(0.0, |sp| sp.effect_bonus_coefficient);
    let flat = spell_power.saturating_add(
        auras.total_aura_modifier_by_misc_mask_like_cpp(at::SPELL_AURA_MOD_DAMAGE_DONE, school),
    );
    let pct = f64::from(
        auras
            .total_aura_multiplier_by_misc_mask_like_cpp(
                at::SPELL_AURA_MOD_DAMAGE_PERCENT_DONE,
                school,
            )
            .max(0.0),
    );
    let scaled = ((f64::from(base) + (f64::from(flat) * f64::from(coeff)).round()).max(0.0) * pct)
        .round()
        .clamp(0.0, f64::from(u32::MAX));
    scaled as u32
}

#[allow(clippy::too_many_arguments)]
fn eval_shield_hit_and_damage(
    manager: &MapManager,
    map_id: u16,
    inst: u32,
    atk: ObjectGuid,
    v_lvl: i32,
    v_pos: wow_core::Position,
    shield: ShieldAura,
    school: u32,
    attrs: &[u32; 15],
    diff: u8,
    store: &SpellStore,
    diffs: Option<&wow_data::DifficultyStore>,
) -> Option<(HitRes, bool, u32)> {
    let (_, sid, caster, _, amt) = shield;
    let map = manager.find_map(u32::from(map_id), inst)?.map();
    let unit = unit_ref(map, atk)?;
    let evading = !atk.is_player()
        && map
            .get_typed_creature(atk)
            .is_some_and(wow_entities::Creature::is_evading_attacks_like_cpp);
    if !unit.is_alive()
        || unit.data().health == 0
        || !unit.world().object().is_in_world()
        || unit.has_unit_state(UnitState::IN_FLIGHT.bits())
        || evading
    {
        return None;
    }
    let (raw_hr, reflected) = evaluate_smart_cast_hit_result_like_cpp(
        v_lvl,
        v_pos,
        unit,
        atk.is_player(),
        None,
        sid,
        diff,
        school,
        true,
        Some(store),
        diffs,
    );
    let hit_res = if reflected { HitRes::Hit } else { raw_hr };
    let bypass = (attrs[2] & attr::SPELL_ATTR2_NO_SCHOOL_IMMUNITIES != 0)
        || ((attrs[0] & attr::SPELL_ATTR0_NO_IMMUNITIES != 0)
            && (attrs[3] & attr::SPELL_ATTR3_ALWAYS_HIT != 0));
    let rt_immune = !bypass
        && atk.is_player()
        && [
            at::SPELL_AURA_SCHOOL_IMMUNITY,
            at::SPELL_AURA_DAMAGE_IMMUNITY,
        ]
        .into_iter()
        .any(|ty| {
            let rt = unit.subsystems().auras.runtime_applications_like_cpp();
            let mask = ae::player_aura_effects_full_by_spell_aura_type_like_cpp(rt, store, ty)
                .into_iter()
                .fold(0u32, |acc, eff| acc | (eff.misc_value as u32));
            (mask & school) == school
        });
    let immune = (!bypass && hit_res == HitRes::Immune) || rt_immune;
    let done = caster_done_damage(map, caster, sid, amt, school, attrs, store);
    Some((if immune { HitRes::Hit } else { hit_res }, immune, done))
}

fn mitigate_unit_shield(unit: &mut Unit, school: u32, done_dmg: u32) -> (u32, u32, u32) {
    let mut mana = u32::try_from(unit.get_power(PowerType::Mana)).unwrap_or(0);
    let before = mana;
    let (fin, abs, _) = unit
        .subsystems_mut()
        .auras
        .apply_incoming_damage_mitigation_and_absorbs_like_cpp(school, done_dmg, &mut mana);
    if mana != before {
        unit.set_power(PowerType::Mana, clamp_i32(mana));
    }
    (fin.saturating_add(abs), abs, fin)
}

#[allow(clippy::too_many_lines)]
fn apply_shield_dmg(
    manager: &mut MapManager,
    target: (u16, u32, ObjectGuid),
    dmg_cfg: (u32, u32, u8, bool),
    stores: (&SpellStore, Option<&wow_data::DifficultyStore>),
    out: &mut DamageShieldOutcomeLikeCpp,
) -> ShieldDmgResult {
    let ((map_id, inst, atk), (school, done_dmg, diff, defer_lethal)) = (target, dmg_cfg);
    let empty = ShieldDmgResult {
        original: done_dmg,
        absorbed: 0,
        final_damage: 0,
        overkill: 0,
        log_data: None,
        lethal_player: false,
    };
    let Some(managed) = manager.find_map_mut(u32::from(map_id), inst) else {
        return empty;
    };
    let map = managed.map_mut();
    if atk.is_player() {
        let Some(player) = map.get_typed_player_mut(atk) else {
            return empty;
        };
        let (original, mut absorbed, mut final_damage) =
            mitigate_unit_shield(player.unit_mut(), school, done_dmg);
        if absorbed == 0 && original > 0 {
            let rt = player
                .unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .clone();
            let shields = ae::player_absorb_shields_like_cpp(&rt, stores.0, diff, stores.1, school);
            let abs_res = wow_world_spell::melee_rules::represented_melee_absorb_like_cpp(
                &shields, original, 0.0,
            );
            for spent in &abs_res.consumed {
                ae::write_absorbed_shield_amount_like_cpp(
                    player,
                    spent.slot,
                    spent.effect_index,
                    spent.remaining,
                );
            }
            absorbed = abs_res.absorbed;
            final_damage = original.saturating_sub(absorbed);
        }
        let hp_before = player.unit().data().health;
        let overkill = calc_overkill(final_damage, hp_before);
        let lethal_player = u64::from(final_damage) >= hp_before && hp_before > 0;
        let next_hp = if lethal_player {
            out.attacker_killed = true;
            (!defer_lethal).then(|| {
                player.unit_mut().set_health(0);
                player.unit_mut().set_death_state(DeathState::JustDied);
                0
            })
        } else if final_damage > 0 {
            let next = hp_before.saturating_sub(u64::from(final_damage));
            player.unit_mut().set_health(next);
            Some(next)
        } else {
            None
        };
        if let Some(health) = next_hp {
            let pkt = HealthUpdate {
                guid: atk,
                health: i64::try_from(health).unwrap_or(i64::MAX),
            };
            out.events.push(RuntimeEvent {
                source_guid: atk,
                recipients: RecipientRule::ExplicitPlayer(atk),
                packet_bytes: pkt.to_bytes(),
            });
        }
        return ShieldDmgResult {
            original,
            absorbed,
            final_damage,
            overkill,
            log_data: Some(unit_combat_log_data_for_player_like_cpp(player)),
            lethal_player,
        };
    }
    let Some(creature) = map.get_typed_creature_mut(atk) else {
        return empty;
    };
    let (original, absorbed, final_damage) =
        mitigate_unit_shield(creature.unit_mut(), school, done_dmg);
    let overkill = calc_overkill(final_damage, creature.unit().data().health);
    let mut died = false;
    if final_damage > 0 {
        let now_s = wow_entities::game_time_secs_like_cpp();
        let now_ms = u64::from(wow_world_core::session::game_time_ms_like_cpp());
        died = creature.apply_ai_damage_before_death_state_at_game_time_like_cpp(
            final_damage,
            now_ms,
            now_s,
        );
        if died {
            creature.set_kill_death_state_runtime_like_cpp(now_s);
            creature.unit_mut().set_health(0);
            out.attacker_killed = true;
        }
        if let Some(upd) =
            unit_values_update_to_update_object(atk, map_id, &creature.unit().values_update())
        {
            out.events
                .push(vis_event(atk, map_id, inst, upd.to_bytes()));
        }
    }
    let log_data = Some(unit_combat_log_data_for_creature_like_cpp(creature));
    if died {
        map.record_pending_creature_died_event_like_cpp(atk);
    }
    ShieldDmgResult {
        original,
        absorbed,
        final_damage,
        overkill,
        log_data,
        lethal_player: false,
    }
}

/// Apply C++ `Unit::DealMeleeDamage` `SPELL_AURA_DAMAGE_SHIELD` (`15`) reflections
/// (`Unit.cpp:1541-1593`) after a melee hit lands with `melee_dmg > 0`.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn apply_damage_shield_for_melee_hit_on_map_like_cpp(
    manager: &mut MapManager,
    map_id: u16,
    inst: u32,
    atk: ObjectGuid,
    victim: ObjectGuid,
    melee_dmg: u32,
    cfg: &CreatureAggroConfigLikeCpp,
    defer_lethal_player: bool,
) -> DamageShieldOutcomeLikeCpp {
    let mut out = DamageShieldOutcomeLikeCpp::default();
    if melee_dmg == 0 || atk == victim || atk.is_empty() || victim.is_empty() {
        return out;
    }
    let Some(store) = cfg.spell_store.as_deref() else {
        return out;
    };
    let diffs = cfg.difficulty_store.as_deref();
    let Some((diff, shields, v_lvl, v_pos)) =
        manager
            .find_map(u32::from(map_id), inst)
            .and_then(|managed| {
                let unit = unit_ref(managed.map(), victim)?;
                let diff = managed.difficulty();
                let sh = collect_auras(unit, at::SPELL_AURA_DAMAGE_SHIELD, store, diff, cfg);
                Some((diff, sh, unit.data().level, unit.world().position()))
            })
    else {
        return out;
    };
    for shield in shields {
        let (_, sid, _, misc1, _) = shield;
        let school = store
            .school_mask_for_difficulty_like_cpp(sid, diff, diffs)
            .filter(|&mask| mask != 0)
            .map(u32::from)
            .or_else(|| u32::try_from(misc1).ok().filter(|&mask| mask != 0))
            .unwrap_or(1);
        let attrs = store
            .misc_attributes_for_difficulty_like_cpp(sid, diff, diffs)
            .unwrap_or([0; 15]);
        let Some((hit_res, immune, done_dmg)) = eval_shield_hit_and_damage(
            manager, map_id, inst, atk, v_lvl, v_pos, shield, school, &attrs, diff, store, diffs,
        ) else {
            break;
        };
        if hit_res != HitRes::Hit {
            let entry = SpellMissLogEntry {
                victim: atk,
                miss_reason: hit_res.to_spell_miss_reason_like_cpp() as u8,
            };
            let pkt = SpellMissLog {
                spell_id: sid,
                caster: victim,
                entries: vec![entry],
            };
            out.events
                .push(vis_event(victim, map_id, inst, pkt.to_bytes()));
            continue;
        }
        if immune {
            let pkt = SpellOrDamageImmunePkt {
                caster_guid: victim,
                victim_guid: atk,
                spell_id: u32::try_from(sid).unwrap_or(0),
                is_periodic: false,
            };
            out.events
                .push(vis_event(victim, map_id, inst, pkt.to_bytes()));
            continue;
        }
        if done_dmg == 0 {
            continue;
        }
        let dmg_res = apply_shield_dmg(
            manager,
            (map_id, inst, atk),
            (school, done_dmg, diff, defer_lethal_player),
            (store, diffs),
            &mut out,
        );
        if dmg_res.lethal_player && defer_lethal_player {
            let key = MapKey::new(u32::from(map_id), inst);
            out.pending_player_death =
                Some(admit_map_player_death(manager, key, atk, victim, true));
        }
        out.total_reflected_damage = out
            .total_reflected_damage
            .saturating_add(dmg_res.final_damage);
        let pkt = SpellDamageShield {
            attacker: victim,
            defender: atk,
            spell_id: sid,
            total_damage: clamp_i32(dmg_res.final_damage),
            original_damage: clamp_i32(dmg_res.original),
            overkill: dmg_res.overkill,
            school_mask: clamp_i32(school),
            log_absorbed: clamp_i32(dmg_res.absorbed),
            log_data: dmg_res.log_data,
        };
        out.events
            .push(vis_event(victim, map_id, inst, pkt.to_bytes()));
    }
    out
}

fn is_valid_magnet(
    map: &ManagedMapInnerLikeCpp,
    atk: ObjectGuid,
    mag: ObjectGuid,
    need_los: bool,
    cfg: &CreatureAggroConfigLikeCpp,
) -> bool {
    let (Some(atk_u), Some(mag_u)) = (unit_ref(map, atk), unit_ref(map, mag)) else {
        return false;
    };
    let evading = !mag.is_player()
        && map
            .get_typed_creature(mag)
            .is_some_and(wow_entities::Creature::is_evading_attacks_like_cpp);
    let flags = mag_u.unit_flags_like_cpp();
    let blocked = !mag_u.is_alive()
        || mag_u.data().health == 0
        || !mag_u.world().object().is_in_world()
        || mag_u.has_unit_state(UnitState::IN_FLIGHT.bits())
        || evading
        || !atk_u.world().in_same_phase(mag_u.world())
        || flags.intersects(
            UnitFlags::NON_ATTACKABLE | UnitFlags::NON_ATTACKABLE_2 | UnitFlags::UNINTERACTIBLE,
        )
        || (atk.is_player() && flags.contains(UnitFlags::IMMUNE_TO_PC))
        || (!atk.is_player() && flags.contains(UnitFlags::IMMUNE_TO_NPC));
    if blocked {
        return false;
    }
    let friendly = cfg.faction_template_store.as_deref().is_some_and(|fs| {
        let (Ok(af), Ok(mf)) = (
            u32::try_from(atk_u.data().faction_template),
            u32::try_from(mag_u.data().faction_template),
        ) else {
            return false;
        };
        fs.get(af).zip(fs.get(mf)).is_some_and(|(lhs, rhs)| {
            lhs.is_friendly_to_like_cpp(rhs) || rhs.is_friendly_to_like_cpp(lhs)
        })
    });
    !friendly
        && (!need_los || is_creature_melee_los_clear_like_cpp(mag_u.world(), atk_u.world(), map))
}

fn consume_redirect_charge(
    manager: &mut MapManager,
    map_id: u16,
    inst: u32,
    victim: ObjectGuid,
    slot: u8,
    sid: i32,
) -> Option<RuntimeEvent> {
    let map = manager.find_map_mut(u32::from(map_id), inst)?.map_mut();
    let unit = if victim.is_player() {
        map.get_typed_player_mut(victim)?.unit_mut()
    } else {
        map.get_typed_creature_mut(victim)?.unit_mut()
    };
    let auras = &mut unit.subsystems_mut().auras;
    let rem = if auras
        .aura_proc_state_like_cpp(slot)
        .is_some_and(|state| state.using_charges)
    {
        auras
            .aura_proc_state_mut_or_init_like_cpp(slot, 1, Instant::now())
            .drop_charge()
            .unwrap_or(0)
    } else {
        0
    };
    let aura_data = if rem > 0 {
        let prov = auras.aura_cast_provenance_like_cpp(slot);
        auras
            .runtime_application_like_cpp(slot)
            .map(|app| AuraDataInfoLikeCpp {
                cast_id: prov.cast_id,
                spell_id: app.spell_id,
                spell_visual_id: prov.spell_visual_id,
                flags: app.aura_flags as u16,
                active_flags: app.effect_mask,
                caster_guid: app.caster_guid,
                cast_level: u16::from(prov.caster_level.unwrap_or(1)),
                applications: rem,
                duration_ms: (app.duration_total >= 0).then_some(app.duration_total),
                remaining_ms: (app.duration_remaining >= 0).then_some(app.duration_remaining),
                points: Vec::new(),
            })
    } else {
        let rm: Vec<AppliedAuraRef> = auras
            .applied_auras
            .iter()
            .copied()
            .filter(|ap| ap.slot == slot && u32::try_from(sid).ok() == Some(ap.spell_id))
            .collect();
        for ap in rm {
            auras.unapply_aura(ap, 1);
            auras.remove_owned_by_aura_ref_like_cpp(ap.aura_ref());
        }
        let _ = auras.remove_runtime_application_like_cpp(slot);
        let _ = auras.clear_visible(slot);
        None
    };
    let pkt = AuraUpdate {
        unit_guid: victim,
        update_all: false,
        auras: vec![AuraInfoLikeCpp { slot, aura_data }],
    };
    Some(vis_event(victim, map_id, inst, pkt.to_bytes()))
}

#[allow(clippy::too_many_arguments)]
fn resolve_redirect(
    manager: &mut MapManager,
    map_id: u16,
    inst: u32,
    atk: ObjectGuid,
    victim: ObjectGuid,
    aura_ty: i32,
    need_los: bool,
    cfg: &CreatureAggroConfigLikeCpp,
) -> RedirectTargetOutcomeLikeCpp {
    let mut res = RedirectTargetOutcomeLikeCpp {
        target_guid: victim,
        redirected: false,
        events: Vec::new(),
    };
    let Some(store) = cfg.spell_store.as_deref() else {
        return res;
    };
    let effs = {
        let Some(managed) = manager.find_map(u32::from(map_id), inst) else {
            return res;
        };
        let Some(unit) = unit_ref(managed.map(), victim) else {
            return res;
        };
        collect_auras(unit, aura_ty, store, managed.difficulty(), cfg)
    };
    for (slot, sid, mag, _, _) in effs {
        if mag.is_empty() || mag == victim || mag == atk {
            continue;
        }
        let valid = manager
            .find_map(u32::from(map_id), inst)
            .is_some_and(|managed| is_valid_magnet(managed.map(), atk, mag, need_los, cfg));
        if !valid {
            continue;
        }
        if let Some(ev) = consume_redirect_charge(manager, map_id, inst, victim, slot, sid) {
            res.events.push(ev);
        }
        res.target_guid = mag;
        res.redirected = true;
        return res;
    }
    res
}

/// C++ `Unit::GetMeleeHitRedirectTarget` (`111`, Intervene, `Unit.cpp:6363-6378`).
pub fn resolve_melee_hit_redirect_on_map_like_cpp(
    manager: &mut MapManager,
    map_id: u16,
    inst: u32,
    atk: ObjectGuid,
    victim: ObjectGuid,
    cfg: &CreatureAggroConfigLikeCpp,
) -> RedirectTargetOutcomeLikeCpp {
    resolve_redirect(
        manager,
        map_id,
        inst,
        atk,
        victim,
        at::SPELL_AURA_INTERCEPT_MELEE_RANGED_ATTACKS,
        true,
        cfg,
    )
}

/// C++ `WorldObject::GetMagicHitRedirectTarget` (`96`, Grounding Totem, `Object.cpp:3251-3286`).
pub fn resolve_magic_hit_redirect_on_map_like_cpp(
    manager: &mut MapManager,
    map_id: u16,
    inst: u32,
    caster: ObjectGuid,
    victim: ObjectGuid,
    attrs: &[u32; 15],
    cfg: &CreatureAggroConfigLikeCpp,
) -> RedirectTargetOutcomeLikeCpp {
    let skip = (attrs[0] & attr::SPELL_ATTR0_IS_ABILITY != 0)
        || (attrs[1] & SPELL_ATTR1_NO_REDIRECTION_LIKE_CPP != 0)
        || (attrs[0] & attr::SPELL_ATTR0_NO_IMMUNITIES != 0);
    if skip {
        return RedirectTargetOutcomeLikeCpp {
            target_guid: victim,
            redirected: false,
            events: Vec::new(),
        };
    }
    resolve_redirect(
        manager,
        map_id,
        inst,
        caster,
        victim,
        at::SPELL_AURA_SPELL_MAGNET,
        false,
        cfg,
    )
}

/// C++ `Spell::SelectExplicitTargets` (`Spell.cpp:707-734`) redirect hook for creature casts.
pub fn redirect_spell_target_like_cpp(
    manager: &mut MapManager,
    ids: (u16, u32, ObjectGuid, ObjectGuid, bool),
    ctx: (&SpellInfo, &CreatureAggroConfigLikeCpp, &mut RuntimePlan),
) -> ObjectGuid {
    let ((map_id, inst, caster, target, reflected), (spell, cfg, plan)) = (ids, ctx);
    if reflected {
        return caster;
    }
    let Some(store) = cfg.spell_store.as_deref() else {
        return target;
    };
    if caster == target || represented_spell_is_positive_like_cpp(spell) {
        return target;
    }
    let diff = manager
        .find_map(u32::from(map_id), inst)
        .map_or(0, |managed| managed.difficulty());
    let diffs = cfg.difficulty_store.as_deref();
    let attrs = store
        .misc_attributes_for_difficulty_like_cpp(spell.spell_id, diff, diffs)
        .unwrap_or([0; 15]);
    let school = store
        .school_mask_for_difficulty_like_cpp(spell.spell_id, diff, diffs)
        .unwrap_or(0);
    let out = match store.spell_dmg_class_for_difficulty_like_cpp(spell.spell_id, diff, diffs) {
        Some(1) => resolve_magic_hit_redirect_on_map_like_cpp(
            manager, map_id, inst, caster, target, &attrs, cfg,
        ),
        Some(2 | 3) => {
            resolve_melee_hit_redirect_on_map_like_cpp(manager, map_id, inst, caster, target, cfg)
        }
        None if (attrs[0] & attr::SPELL_ATTR0_IS_ABILITY == 0) && ((school & 0x01) == 0) => {
            resolve_magic_hit_redirect_on_map_like_cpp(
                manager, map_id, inst, caster, target, &attrs, cfg,
            )
        }
        _ => return target,
    };
    plan.events.extend(out.events);
    out.target_guid
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::smart_script_pending_casts::apply_smart_cast_aura_to_unit_state_like_cpp;
    use std::sync::Arc;
    use wow_constants::ServerOpcodes;
    use wow_core::Position;
    use wow_data::SpellHitMetadataLikeCpp;
    use wow_world_test_support::canonical_creatures::shared_canonical_map_manager;
    use wow_world_test_support::creature_ai::creature_ai_test_spell_info_like_cpp;
    use wow_world_test_support::map_objects::{
        add_canonical_test_creature_on_map, add_canonical_test_player_on_map, test_creature_guid,
    };

    #[test]
    #[allow(clippy::too_many_lines)]
    fn damage_shield_and_redirects_match_cpp() {
        let canonical = shared_canonical_map_manager();
        let player = ObjectGuid::create_player(1, 232_001);
        let warrior = ObjectGuid::create_player(1, 232_002);
        let mob = test_creature_guid(232_003);
        let totem = test_creature_guid(232_004);
        let pos = |pos_x| Position::new(pos_x, 0.0, 0.0, 0.0);
        add_canonical_test_player_on_map(&canonical, player, pos(5.0), 0, 0);
        add_canonical_test_player_on_map(&canonical, warrior, pos(6.0), 0, 0);
        add_canonical_test_creature_on_map(&canonical, mob, 1, pos(0.0), 0, 0, 0);
        add_canonical_test_creature_on_map(&canonical, totem, 5925, pos(7.0), 0, 0, 0);
        let mut store = SpellStore::new();
        let bolt = creature_ai_test_spell_info_like_cpp(686, 6, 0);
        store.insert(686, bolt.clone());
        let meta = SpellHitMetadataLikeCpp {
            defense_type: 1,
            school_mask: 0x20,
            ..Default::default()
        };
        store.insert_spell_hit_metadata_for_difficulty_like_cpp(686, 0, meta);
        let cfg = CreatureAggroConfigLikeCpp {
            spell_store: Some(Arc::new(store)),
            ..Default::default()
        };
        let add_aura =
            |auras: &mut wow_entities::AuraSubsystem, caster, target, sid, ty, amt, misc| {
                let _ = apply_smart_cast_aura_to_unit_state_like_cpp(
                    auras,
                    caster,
                    target,
                    ObjectGuid::EMPTY,
                    sid,
                    0,
                    60,
                    60_000,
                    true,
                    &[(0, ty, amt, misc)],
                );
            };
        let mut mgr = canonical.lock().unwrap();
        {
            let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
            for guid in [player, warrior] {
                let pl = map.get_typed_player_mut(guid).unwrap();
                pl.unit_mut().set_max_health(100);
                pl.unit_mut().set_health(100);
            }
            {
                let tot = map.get_typed_creature_mut(totem).unwrap();
                tot.unit_mut().set_max_health(100);
                tot.unit_mut().set_health(100);
            }
            let pl = map.get_typed_player_mut(player).unwrap();
            let p_auras = &mut pl.unit_mut().subsystems_mut().auras;
            add_aura(
                p_auras,
                player,
                player,
                467,
                at::SPELL_AURA_DAMAGE_SHIELD,
                25,
                0x08,
            );
            add_aura(
                p_auras,
                warrior,
                player,
                3411,
                at::SPELL_AURA_INTERCEPT_MELEE_RANGED_ATTACKS,
                0,
                0,
            );
            add_aura(
                p_auras,
                totem,
                player,
                8178,
                at::SPELL_AURA_SPELL_MAGNET,
                0,
                0,
            );
            p_auras.register_applied_aura_effect_like_cpp(
                AppliedAuraRef::new(17, player, 9, 1),
                at::SPELL_AURA_SCHOOL_ABSORB,
                15,
                0x7F,
            );
            let cr = map.get_typed_creature_mut(mob).unwrap();
            cr.unit_mut().set_max_health(20);
            cr.unit_mut().set_health(20);
            cr.unit_mut()
                .subsystems_mut()
                .auras
                .register_applied_aura_effect_like_cpp(
                    AppliedAuraRef::new(14916, mob, 0, 1),
                    at::SPELL_AURA_DAMAGE_SHIELD,
                    40,
                    0x04,
                );
        }
        let run_shield = |mgr: &mut MapManager, atk, vic, dmg| {
            apply_damage_shield_for_melee_hit_on_map_like_cpp(mgr, 0, 0, atk, vic, dmg, &cfg, false)
        };
        // 1. Creature damage shield reflects onto player through absorb (40 - 15 = 25).
        assert_eq!(
            run_shield(&mut mgr, player, mob, 12).total_reflected_damage,
            25
        );
        // 2. Intervene (111) melee redirect consumes charge and does not double-fire.
        let melee_redir =
            resolve_melee_hit_redirect_on_map_like_cpp(&mut mgr, 0, 0, mob, player, &cfg);
        assert!(
            melee_redir.redirected
                && melee_redir.target_guid == warrior
                && melee_redir.events.len() == 1
        );
        assert!(
            !resolve_melee_hit_redirect_on_map_like_cpp(&mut mgr, 0, 0, mob, player, &cfg)
                .redirected
        );
        // 3. Grounding Totem (96) creature cast redirect + SPELL_ATTR1_NO_REDIRECTION bypass.
        let mut plan = RuntimePlan::default();
        assert_eq!(
            redirect_spell_target_like_cpp(
                &mut mgr,
                (0, 0, mob, player, false),
                (&bolt, &cfg, &mut plan)
            ),
            totem
        );
        assert_eq!(plan.events.len(), 1);
        let mut no_redir = [0u32; 15];
        no_redir[1] = SPELL_ATTR1_NO_REDIRECTION_LIKE_CPP;
        let p_auras = &mut mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .auras;
        add_aura(
            p_auras,
            totem,
            player,
            8178,
            at::SPELL_AURA_SPELL_MAGNET,
            0,
            0,
        );
        assert!(
            !resolve_magic_hit_redirect_on_map_like_cpp(
                &mut mgr, 0, 0, mob, player, &no_redir, &cfg
            )
            .redirected
        );
        // 4. School immunity emits SMSG_SPELL_OR_DAMAGE_IMMUNE (0x2c2c) with 0 damage.
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .auras
            .register_applied_aura_effect_like_cpp(
                AppliedAuraRef::new(45438, player, 10, 1),
                at::SPELL_AURA_SCHOOL_IMMUNITY,
                0,
                0x7F,
            );
        let imm = run_shield(&mut mgr, player, mob, 10);
        assert_eq!(imm.total_reflected_damage, 0);
        let imm_op = (ServerOpcodes::SpellOrDamageImmune as u16).to_le_bytes();
        assert!(
            imm.events
                .iter()
                .any(|ev| ev.packet_bytes.starts_with(&imm_op))
        );
        // 5. Player Thorns kills attacking creature and emits SMSG_SPELL_DAMAGE_SHIELD (0x2c2e); 0 dmg is no-op.
        let p2c = run_shield(&mut mgr, mob, player, 10);
        assert!(p2c.attacker_killed && p2c.total_reflected_damage == 25);
        let shield_op = (ServerOpcodes::SpellDamageShield as u16).to_le_bytes();
        assert!(
            p2c.events
                .iter()
                .any(|ev| ev.packet_bytes.starts_with(&shield_op))
        );
        assert_eq!(
            run_shield(&mut mgr, mob, player, 0).total_reflected_damage,
            0
        );
    }
}
