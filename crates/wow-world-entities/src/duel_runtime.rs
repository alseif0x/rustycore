// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical live duel lifecycle (`Spell::EffectDuel`, `Player::UpdateDuelFlag`,
//! `Player::CheckDuelDistance`, `Unit::DealDamage` 1-HP interception, and
//! `Player::DuelComplete`) (Wave P2.202 / `#48`).
//!
//! All `MapManager` locks are short and strictly synchronous; every packet
//! (`SMSG_DUEL_COMPLETE`, `SMSG_DUEL_WINNER`, `SMSG_DUEL_OUT_OF_BOUNDS`,
//! `SMSG_DUEL_IN_BOUNDS`, `SMSG_SPELL_GO`, `SMSG_AURA_UPDATE`, `SMSG_POWER_UPDATE`,
//! `SMSG_UPDATE_OBJECT`, `SMSG_CRITERIA_UPDATE`, `SMSG_ACHIEVEMENT_EARNED`) is
//! delivered strictly outside `MapManager` locks.

use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Instant;

use wow_constants::PowerType;
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_entities::{
    AccessorObjectKind, AppliedAuraRef, GameObject, MapObjectRecord, PLAYER_DATA_DUEL_ARBITER_BIT,
    PLAYER_DATA_DUEL_TEAM_BIT, PLAYER_DATA_PARENT_BIT, PlayerDuelCompleteTypeLikeCpp,
    PlayerDuelInfoLikeCpp, PlayerDuelRuntimeLikeCpp, PlayerDuelStateLikeCpp,
    SPELL_AURA_INTERRUPT_FLAG2_DUEL_END_LIKE_CPP,
};
use wow_map::ManagedMapInnerLikeCpp;
use wow_packet::ServerPacket;
use wow_packet::packets::combat::PowerUpdate;
use wow_packet::packets::misc::{
    AchievementEarned, AchievementProgress, AuraInfoLikeCpp, AuraUpdate, CriteriaUpdate,
    DuelComplete, DuelInBounds, DuelOutOfBounds, DuelWinner, EarnedAchievement,
};
use wow_packet::packets::spell::{SpellCastVisual, SpellGoPkt, SpellTargetData};
use wow_packet::packets::update::{PlayerDataValuesDeltaUpdate, UpdateObject};
use wow_world_core::session::{CriteriaProgressModeLikeCpp, CriteriaTypeLikeCpp, SessionCore};

use crate::charm_possess_runtime::{
    PendingControlPacketLikeCpp, deliver_charm_transition_packets_from_core_like_cpp,
};

/// C++ `SPELL_DUEL` (`DuelHandler.cpp:26`).
pub const SPELL_DUEL_LIKE_CPP: u32 = 7266;
/// C++ `SPELL_MOUNTED_DUEL` (`DuelHandler.cpp:27`).
pub const SPELL_MOUNTED_DUEL_LIKE_CPP: u32 = 62875;
/// C++ beg emote spell cast on surrender / 1-HP loss (`DuelHandler.cpp:100`, `Unit.cpp:1121`).
pub const SPELL_DUEL_BEG_EMOTE_LIKE_CPP: u32 = 7267;
/// C++ victory emote spell cast on winner (`Player.cpp:7607`).
pub const SPELL_DUEL_VICTORY_EMOTE_LIKE_CPP: u32 = 52852;
/// C++ `DUEL_COUNTDOWN` duration in seconds (`DuelHandler.cpp:72-73`).
pub const DUEL_COUNTDOWN_SECS_LIKE_CPP: u64 = 3;
/// C++ `CheckDuelDistance` outer radius in yards (`Player.cpp:7505`).
pub const DUEL_OUT_OF_BOUNDS_DISTANCE_LIKE_CPP: f32 = 50.0;
/// C++ `CheckDuelDistance` return-in-bounds radius in yards (`Player.cpp:7514`).
pub const DUEL_IN_BOUNDS_DISTANCE_LIKE_CPP: f32 = 40.0;
/// C++ `CheckDuelDistance` flee countdown in seconds (`Player.cpp:7507`).
pub const DUEL_OUT_OF_BOUNDS_TIMEOUT_SECS_LIKE_CPP: u64 = 10;
/// Default duel arbiter flag GameObject entry (`spell_effect.EffectMiscValue[0]` for spell 7266).
pub const DUEL_FLAG_DEFAULT_ENTRY_LIKE_CPP: u32 = 21680;

const AFLAG_POSITIVE_LIKE_CPP: u32 = 0x0000_0100;
const TYPEID_PLAYER_BIT_LIKE_CPP: u32 = 1 << 6;
const UNIT_BYTE2_FLAG_PVP_LIKE_CPP: u8 = 0x01;

static NEXT_DUEL_EMOTE_CAST_COUNTER: AtomicI64 = AtomicI64::new(7_000_000);

/// Outcome of a map-locked [`complete_player_duel_on_map_like_cpp`] pass.
#[derive(Debug, Clone, Default)]
pub struct DuelCompleteOutcomeLikeCpp {
    pub completed: bool,
    pub loser_guid: ObjectGuid,
    pub winner_guid: ObjectGuid,
    pub complete_type: Option<PlayerDuelCompleteTypeLikeCpp>,
    pub arbiter_removed: bool,
    pub beg_spell_cast: bool,
    pub victory_spell_cast: bool,
    pub stripped_auras: usize,
    pub packets: Vec<PendingControlPacketLikeCpp>,
}

/// Outcome of a single [`tick_player_duel_from_core_like_cpp`] tick.
#[derive(Debug, Clone, Default)]
pub struct DuelTickOutcomeLikeCpp {
    pub started_in_progress: bool,
    pub went_out_of_bounds: bool,
    pub returned_in_bounds: bool,
    pub completed: Option<DuelCompleteOutcomeLikeCpp>,
}

fn next_duel_emote_cast_guid_like_cpp(map_id: u16, spell_id: u32) -> ObjectGuid {
    let counter = NEXT_DUEL_EMOTE_CAST_COUNTER.fetch_add(1, Ordering::Relaxed);
    ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, map_id, 0, spell_id, counter)
}

fn set_player_mask_bit(mask: &mut [u32], bit: usize) {
    let block = bit / 32;
    let offset = bit % 32;
    if let Some(slot) = mask.get_mut(block) {
        *slot |= 1u32 << offset;
    }
}

fn build_duel_fields_values_update_bytes_like_cpp(
    player_guid: ObjectGuid,
    map_id: u16,
    duel_arbiter: Option<ObjectGuid>,
    duel_team: Option<u32>,
) -> Vec<u8> {
    let mut data = PlayerDataValuesDeltaUpdate {
        changed_object_type_mask: TYPEID_PLAYER_BIT_LIKE_CPP,
        ..Default::default()
    };
    set_player_mask_bit(&mut data.player_data_mask, PLAYER_DATA_PARENT_BIT);
    if let Some(arbiter) = duel_arbiter {
        set_player_mask_bit(&mut data.player_data_mask, PLAYER_DATA_DUEL_ARBITER_BIT);
        data.duel_arbiter = arbiter;
    }
    if let Some(team) = duel_team {
        set_player_mask_bit(&mut data.player_data_mask, PLAYER_DATA_DUEL_TEAM_BIT);
        data.duel_team = team;
    }
    UpdateObject::full_player_values_update(player_guid, map_id, data).to_bytes()
}

fn build_self_emote_spell_go_bytes_like_cpp(
    caster_guid: ObjectGuid,
    map_id: u16,
    spell_id: u32,
) -> Vec<u8> {
    SpellGoPkt {
        cast_data: Default::default(),
        caster: caster_guid,
        cast_id: next_duel_emote_cast_guid_like_cpp(map_id, spell_id),
        original_cast_id: ObjectGuid::EMPTY,
        spell_id: spell_id as i32,
        visual: SpellCastVisual::default(),
        cast_flags: 0,
        cast_flags_ex: 0,
        cast_time_ms: 0,
        target: SpellTargetData {
            unit: caster_guid,
            ..Default::default()
        },
        hit_targets: vec![caster_guid],
        miss_targets: Vec::new(),
    }
    .to_bytes()
}

fn collect_duel_recipients_on_map_like_cpp(
    map: &ManagedMapInnerLikeCpp,
    primary: ObjectGuid,
    secondary: ObjectGuid,
) -> Vec<ObjectGuid> {
    let mut recipients = Vec::new();
    if !primary.is_empty() {
        recipients.push(primary);
    }
    if !secondary.is_empty() {
        recipients.push(secondary);
    }
    if let Some(player) = map.get_typed_player(primary) {
        recipients.extend(map.message_dist_observers_like_cpp(player.unit().world()));
    }
    if let Some(player) = map.get_typed_player(secondary) {
        recipients.extend(map.message_dist_observers_like_cpp(player.unit().world()));
    }
    recipients.sort_unstable();
    recipients.dedup();
    recipients
}

fn enqueue_instance_packet_to_recipients(
    packets: &mut Vec<PendingControlPacketLikeCpp>,
    recipients: &[ObjectGuid],
    bytes: Vec<u8>,
) {
    for &recipient_guid in recipients {
        packets.push(PendingControlPacketLikeCpp {
            recipient_guid,
            realm_connection: false,
            bytes: bytes.clone(),
        });
    }
}

/// Resolve the controlling player GUID of `attacker_guid` on `map` (`Unit::GetControllingPlayer`,
/// `Unit.cpp:882`).
pub fn controlling_player_guid_on_map_like_cpp(
    map: &ManagedMapInnerLikeCpp,
    attacker_guid: ObjectGuid,
) -> Option<ObjectGuid> {
    if attacker_guid.is_player() {
        return map.get_typed_player(attacker_guid).map(|_| attacker_guid);
    }
    let unit = if attacker_guid.is_pet() {
        map.get_typed_pet(attacker_guid)
            .map(|p| p.creature().unit())
    } else if attacker_guid.is_creature_or_vehicle() {
        map.get_typed_creature(attacker_guid).map(|c| c.unit())
    } else {
        None
    }?;
    let ctrl = &unit.subsystems().control;
    ctrl.charmer_guid
        .or(ctrl.owner_guid)
        .filter(|guid| guid.is_player() && map.get_typed_player(*guid).is_some())
}

/// C++ `Unit::DealDamage` (`Unit.cpp:876-886`) 1-HP fatal-blow check for an active duel.
///
/// Returns `Some(clamped_damage)` leaving `victim_guid` at `1` HP when `victim_guid` is in an
/// `InProgress` duel against `attacker_guid` (or its controlling player) and
/// `damage_taken >= pre_hit_health - 1`.
pub fn check_duel_lethal_interception_on_map_like_cpp(
    map: &ManagedMapInnerLikeCpp,
    victim_guid: ObjectGuid,
    attacker_guid: ObjectGuid,
    pre_hit_health: u64,
    damage_taken: u32,
) -> Option<u32> {
    if pre_hit_health == 0 || damage_taken == 0 {
        return None;
    }
    if u64::from(damage_taken) < pre_hit_health.saturating_sub(1) {
        return None;
    }
    let controller = controlling_player_guid_on_map_like_cpp(map, attacker_guid)?;
    let victim = map.get_typed_player(victim_guid)?;
    if !victim.is_dueling_opponent_in_progress_like_cpp(controller) {
        return None;
    }
    Some(pre_hit_health.saturating_sub(1).min(u32::MAX as u64) as u32)
}

/// C++ `Spell::EffectDuel` (`SpellEffects.cpp:3213-3259`): spawn a real midpoint arbiter
/// `GameObject` on the canonical `Map`, register ownership on `caster_guid`, and initialize
/// `Challenged` duel state + `DuelArbiter` on both players.
#[allow(clippy::too_many_arguments)]
pub fn spawn_duel_arbiter_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    map_id: u32,
    instance_id: u32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    gameobject_entry: u32,
    spell_id: u32,
    arbiter_guid: ObjectGuid,
    to_the_death: bool,
) -> bool {
    let Some((cpos, cfaction, clevel)) = map.get_typed_player(caster_guid).map(|p| {
        (
            p.unit().world().position(),
            p.unit().data().faction_template,
            u32::from(p.level_like_cpp()),
        )
    }) else {
        return false;
    };
    let Some(tpos) = map
        .get_typed_player(target_guid)
        .map(|p| p.unit().world().position())
    else {
        return false;
    };

    let pos = Position::new(
        cpos.x + (tpos.x - cpos.x) / 2.0,
        cpos.y + (tpos.y - cpos.y) / 2.0,
        cpos.z,
        cpos.orientation,
    );

    let mut go = GameObject::new();
    go.world_mut().object_mut().create(arbiter_guid);
    go.world_mut().object_mut().set_entry(gameobject_entry);
    go.set_faction(u32::try_from(cfaction).unwrap_or(0));
    go.set_level(clevel.saturating_add(1));
    go.set_spell_id(spell_id);
    if go.world_mut().set_map(map_id, instance_id).is_err() {
        return false;
    }
    go.world_mut().relocate(pos);
    let _ = map.add_to_map_like_cpp(AccessorObjectKind::GameObject, go.world().clone());
    go.world_mut().object_mut().add_to_world();
    let Ok(record) = MapObjectRecord::new_game_object(go) else {
        return false;
    };
    if map.insert_map_object_record(record).is_err() {
        return false;
    }
    let _ = map.gameobject_add_to_owner_like_cpp(caster_guid, arbiter_guid);
    if let Some(go_mut) = map.get_typed_game_object_mut(arbiter_guid) {
        go_mut.set_created_by(caster_guid);
    }

    let runtime = PlayerDuelRuntimeLikeCpp {
        initiator: caster_guid,
        start_time_secs: 0,
        start_instant: None,
        out_of_bounds_time_secs: None,
        is_mounted: spell_id == SPELL_MOUNTED_DUEL_LIKE_CPP,
        to_the_death,
        pending_melee_knockout: false,
    };

    if let Some(caster) = map.get_typed_player_mut(caster_guid) {
        caster.set_duel_info_like_cpp(Some(PlayerDuelInfoLikeCpp {
            opponent: target_guid,
            state: PlayerDuelStateLikeCpp::Challenged,
        }));
        caster.set_duel_runtime_like_cpp(Some(runtime));
        caster.set_duel_arbiter_like_cpp(Some(arbiter_guid));
    }
    if let Some(target) = map.get_typed_player_mut(target_guid) {
        target.set_duel_info_like_cpp(Some(PlayerDuelInfoLikeCpp {
            opponent: caster_guid,
            state: PlayerDuelStateLikeCpp::Challenged,
        }));
        target.set_duel_runtime_like_cpp(Some(runtime));
        target.set_duel_arbiter_like_cpp(Some(arbiter_guid));
    }
    true
}

/// SessionCore wrapper for [`spawn_duel_arbiter_on_map_like_cpp`].
#[allow(clippy::too_many_arguments)]
pub fn spawn_duel_arbiter_from_core_like_cpp(
    core: &SessionCore,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    gameobject_entry: u32,
    spell_id: u32,
    arbiter_guid: ObjectGuid,
    to_the_death: bool,
) -> bool {
    let Some(manager) = core.canonical_map_manager.as_ref().cloned() else {
        return false;
    };
    let Ok(mut guard) = manager.lock() else {
        return false;
    };
    let mut spawned = false;
    guard.do_for_all_maps_mut(|managed| {
        if spawned {
            return;
        }
        let map_id = managed.map_id();
        let instance_id = managed.instance_id();
        if managed.map().get_typed_player(caster_guid).is_some()
            && managed.map().get_typed_player(target_guid).is_some()
        {
            spawned = spawn_duel_arbiter_on_map_like_cpp(
                managed.map_mut(),
                map_id,
                instance_id,
                caster_guid,
                target_guid,
                gameobject_entry,
                spell_id,
                arbiter_guid,
                to_the_death,
            );
        }
    });
    spawned
}

/// C++ `WorldSession::HandleDuelAccepted` (`DuelHandler.cpp:71-76`): transition both duelists
/// from `Challenged` to `Countdown` and record `start_time_secs = now_secs + 3`.
pub fn begin_duel_countdown_from_core_like_cpp(
    core: &SessionCore,
    player_guid: ObjectGuid,
    opponent_guid: ObjectGuid,
    now_secs: u64,
) -> bool {
    let Some(manager) = core.canonical_map_manager.as_ref().cloned() else {
        return false;
    };
    let Ok(mut guard) = manager.lock() else {
        return false;
    };
    let start_time_secs = now_secs.saturating_add(DUEL_COUNTDOWN_SECS_LIKE_CPP);
    let mut updated = false;
    guard.do_for_all_maps_mut(|managed| {
        if updated {
            return;
        }
        let map = managed.map_mut();
        if map.get_typed_player(player_guid).is_none()
            || map.get_typed_player(opponent_guid).is_none()
        {
            return;
        }
        for (guid, opp) in [(player_guid, opponent_guid), (opponent_guid, player_guid)] {
            if let Some(p) = map.get_typed_player_mut(guid) {
                p.set_duel_info_like_cpp(Some(PlayerDuelInfoLikeCpp {
                    opponent: opp,
                    state: PlayerDuelStateLikeCpp::Countdown,
                }));
                let mut rt = p
                    .duel_runtime_like_cpp()
                    .unwrap_or(PlayerDuelRuntimeLikeCpp {
                        initiator: opponent_guid,
                        start_time_secs,
                        start_instant: None,
                        out_of_bounds_time_secs: None,
                        is_mounted: false,
                        to_the_death: false,
                        pending_melee_knockout: false,
                    });
                rt.start_time_secs = start_time_secs;
                p.set_duel_runtime_like_cpp(Some(rt));
            }
        }
        updated = true;
    });
    updated
}

fn stop_player_and_pets_combat_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    player_guid: ObjectGuid,
    full_combat_stop: bool,
) {
    let (pet_guid, controlled): (ObjectGuid, Vec<ObjectGuid>) =
        match map.get_typed_player_mut(player_guid) {
            Some(player) => {
                let unit = player.unit_mut();
                let _ = unit.attack_stop_like_cpp();
                if full_combat_stop {
                    unit.subsystems_mut().combat.end_all_combat();
                    unit.subsystems_mut().combat.clear_attackers();
                    unit.remove_unit_flags_like_cpp(wow_constants::UnitFlags::IN_COMBAT);
                }
                let ctrl = &player.unit().subsystems().control;
                (
                    ctrl.pet_guid(),
                    ctrl.controlled_guids.iter().copied().collect(),
                )
            }
            None => return,
        };
    if !pet_guid.is_empty()
        && let Some(pet) = map.get_typed_pet_mut(pet_guid)
    {
        if full_combat_stop {
            pet.creature_mut().combat_stop();
        } else {
            let _ = pet.creature_mut().unit_mut().attack_stop_like_cpp();
        }
    }
    for guid in controlled {
        if let Some(creature) = map.get_typed_creature_mut(guid) {
            if full_combat_stop {
                creature.combat_stop();
            } else {
                let _ = creature.unit_mut().attack_stop_like_cpp();
            }
        }
    }
}

fn strip_duel_auras_on_player_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    victim_guid: ObjectGuid,
    opponent_guid: ObjectGuid,
    start_instant: Option<Instant>,
    packets: &mut Vec<PendingControlPacketLikeCpp>,
) -> usize {
    let Some(player) = map.get_typed_player_mut(victim_guid) else {
        return 0;
    };
    let auras = &mut player.unit_mut().subsystems_mut().auras;
    let to_remove: Vec<(u8, u32, ObjectGuid)> = auras
        .runtime_applications_like_cpp()
        .values()
        .filter(|app| {
            let is_duel_end_flag =
                (app.aura_interrupt_flags2 & SPELL_AURA_INTERRUPT_FLAG2_DUEL_END_LIKE_CPP) != 0;
            let is_opponent_negative = (app.aura_flags & AFLAG_POSITIVE_LIKE_CPP) == 0
                && app.caster_guid == opponent_guid
                && start_instant.is_none_or(|started| app.applied_at >= started);
            is_duel_end_flag || is_opponent_negative
        })
        .map(|app| {
            (
                app.slot,
                u32::try_from(app.spell_id).unwrap_or(0),
                app.caster_guid,
            )
        })
        .collect();

    if to_remove.is_empty() {
        return 0;
    }

    let mut removed_updates = Vec::with_capacity(to_remove.len());
    for &(slot, spell_u32, caster_guid) in &to_remove {
        let matching: Vec<AppliedAuraRef> = auras
            .applied_auras
            .iter()
            .copied()
            .filter(|a| a.slot == slot && a.spell_id == spell_u32 && a.caster_guid == caster_guid)
            .collect();
        for applied in matching {
            let _ = auras.unapply_aura(applied, 0);
        }
        let _ = auras.clear_visible(slot);
        let _ = auras.remove_runtime_application_like_cpp(slot);
        removed_updates.push(AuraInfoLikeCpp {
            slot,
            aura_data: None,
        });
    }

    packets.push(PendingControlPacketLikeCpp {
        recipient_guid: victim_guid,
        realm_connection: false,
        bytes: AuraUpdate {
            unit_guid: victim_guid,
            update_all: false,
            auras: removed_updates,
        }
        .to_bytes(),
    });
    to_remove.len()
}

/// C++ `Player::DuelComplete(DuelCompleteType)` (`Player.cpp:7530-7650`) on a locked map.
///
/// `loser_guid` is `this` in TrinityCore (the player who fled, surrendered, was knocked to
/// 1 HP, disconnected, or died from an unrelated cause); `opponent` is the winner.
pub fn complete_player_duel_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    map_id: u16,
    loser_guid: ObjectGuid,
    complete_type: PlayerDuelCompleteTypeLikeCpp,
    virtual_realm_address: u32,
    cast_beg_spell: bool,
) -> DuelCompleteOutcomeLikeCpp {
    let mut outcome = DuelCompleteOutcomeLikeCpp::default();
    let Some((duel, runtime, loser_name, loser_team, loser_pvp, loser_arbiter, loser_duel_team)) =
        map.get_typed_player(loser_guid).and_then(|p| {
            let duel = p.duel_info_like_cpp()?;
            Some((
                duel,
                p.duel_runtime_like_cpp(),
                p.unit().world().name().to_string(),
                p.team(),
                (p.unit().data().pvp_flags & UNIT_BYTE2_FLAG_PVP_LIKE_CPP) != 0,
                p.duel_arbiter_like_cpp(),
                p.duel_team_like_cpp(),
            ))
        })
    else {
        return outcome;
    };

    // Re-entrancy guard (`Player.cpp:7537-7542`).
    if duel.state == PlayerDuelStateLikeCpp::Completed {
        return outcome;
    }
    let opponent_guid = duel.opponent;
    if let Some(loser) = map.get_typed_player_mut(loser_guid) {
        loser.set_duel_info_like_cpp(Some(PlayerDuelInfoLikeCpp {
            opponent: opponent_guid,
            state: PlayerDuelStateLikeCpp::Completed,
        }));
    }
    let (opp_name, opp_team, opp_pvp, opp_arbiter, opp_duel_team) =
        match map.get_typed_player_mut(opponent_guid) {
            Some(opp) => {
                if let Some(opp_duel) = opp.duel_info_like_cpp() {
                    opp.set_duel_info_like_cpp(Some(PlayerDuelInfoLikeCpp {
                        opponent: opp_duel.opponent,
                        state: PlayerDuelStateLikeCpp::Completed,
                    }));
                }
                (
                    opp.unit().world().name().to_string(),
                    opp.team(),
                    (opp.unit().data().pvp_flags & UNIT_BYTE2_FLAG_PVP_LIKE_CPP) != 0,
                    opp.duel_arbiter_like_cpp(),
                    opp.duel_team_like_cpp(),
                )
            }
            None => (String::new(), 0, false, None, 0),
        };

    let arbiter_guid = loser_arbiter.or(opp_arbiter);
    let initiator_guid = runtime
        .map(|rt| rt.initiator)
        .filter(|g| !g.is_empty())
        .unwrap_or(loser_guid);
    let start_instant = runtime.and_then(|rt| rt.start_instant);
    let observers = collect_duel_recipients_on_map_like_cpp(map, loser_guid, opponent_guid);

    // 1. `SMSG_DUEL_COMPLETE` to both participants (`Player.cpp:7547-7551`).
    let duel_complete_bytes = DuelComplete {
        started: complete_type != PlayerDuelCompleteTypeLikeCpp::Interrupted,
    }
    .to_bytes();
    for recipient_guid in [loser_guid, opponent_guid] {
        if !recipient_guid.is_empty() {
            outcome.packets.push(PendingControlPacketLikeCpp {
                recipient_guid,
                realm_connection: false,
                bytes: duel_complete_bytes.clone(),
            });
        }
    }

    // 2. `SMSG_DUEL_WINNER` to participants + nearby set (`Player.cpp:7553-7563`).
    if complete_type != PlayerDuelCompleteTypeLikeCpp::Interrupted {
        let is_won = complete_type == PlayerDuelCompleteTypeLikeCpp::Won;
        let winner_bytes = DuelWinner {
            beaten_name: if is_won {
                opp_name.clone()
            } else {
                loser_name.clone()
            },
            winner_name: if is_won {
                loser_name.clone()
            } else {
                opp_name.clone()
            },
            beaten_virtual_realm_address: virtual_realm_address,
            winner_virtual_realm_address: virtual_realm_address,
            fled: !is_won,
        }
        .to_bytes();
        enqueue_instance_packet_to_recipients(&mut outcome.packets, &observers, winner_bytes);
    }

    // 3. Stop combat / attacking (`Player.cpp:7570-7587`, `Unit.cpp:1118-1119`, `DuelHandler.cpp:97-98`).
    match complete_type {
        PlayerDuelCompleteTypeLikeCpp::Won => {
            stop_player_and_pets_combat_on_map_like_cpp(map, loser_guid, true);
            stop_player_and_pets_combat_on_map_like_cpp(map, opponent_guid, true);
        }
        PlayerDuelCompleteTypeLikeCpp::Fled => {
            let same_team = loser_team == opp_team;
            if same_team || !loser_pvp {
                stop_player_and_pets_combat_on_map_like_cpp(map, loser_guid, false);
            }
            if same_team || !opp_pvp {
                stop_player_and_pets_combat_on_map_like_cpp(map, opponent_guid, false);
            }
        }
        PlayerDuelCompleteTypeLikeCpp::Interrupted => {}
    }

    // 4. Emote spells: beg (`7267`) on loser surrender/knockout, victory (`52852`) on winner (`Player.cpp:7606-7607`).
    if cast_beg_spell {
        let bytes = build_self_emote_spell_go_bytes_like_cpp(
            loser_guid,
            map_id,
            SPELL_DUEL_BEG_EMOTE_LIKE_CPP,
        );
        enqueue_instance_packet_to_recipients(&mut outcome.packets, &observers, bytes);
        outcome.beg_spell_cast = true;
    }
    if complete_type != PlayerDuelCompleteTypeLikeCpp::Interrupted && !opponent_guid.is_empty() {
        let bytes = build_self_emote_spell_go_bytes_like_cpp(
            opponent_guid,
            map_id,
            SPELL_DUEL_VICTORY_EMOTE_LIKE_CPP,
        );
        enqueue_instance_packet_to_recipients(&mut outcome.packets, &observers, bytes);
        outcome.victory_spell_cast = true;
    }

    // 5. Remove Duel Flag GameObject (`Player.cpp:7610-7612`).
    if let Some(flag_guid) = arbiter_guid {
        if let Some(initiator) = map.get_typed_player_mut(initiator_guid) {
            let _ = initiator
                .unit_mut()
                .subsystems_mut()
                .control
                .remove_owned_gameobject_like_cpp(flag_guid);
        }
        if map.get_typed_game_object(flag_guid).is_some() {
            let _ = map.remove_from_map_like_cpp(flag_guid, true);
            outcome.arbiter_removed = true;
        }
    }

    // 6. Strip opponent-cast negative auras (`applied_at >= start`) & `DuelEnd` auras (`Player.cpp:7615-7636`).
    outcome.stripped_auras += strip_duel_auras_on_player_like_cpp(
        map,
        opponent_guid,
        loser_guid,
        start_instant,
        &mut outcome.packets,
    );
    outcome.stripped_auras += strip_duel_auras_on_player_like_cpp(
        map,
        loser_guid,
        opponent_guid,
        start_instant,
        &mut outcome.packets,
    );

    // 7. Clear combo points + DuelArbiter + DuelTeam + duel info on both players (`Player.cpp:7639-7649`).
    for (guid, had_arbiter, prev_team) in [
        (loser_guid, loser_arbiter.is_some(), loser_duel_team),
        (opponent_guid, opp_arbiter.is_some(), opp_duel_team),
    ] {
        let mut cleared_cp = false;
        if let Some(player) = map.get_typed_player_mut(guid) {
            player.clear_duel_like_cpp();
            let unit = player.unit_mut();
            if unit.get_power_index(PowerType::ComboPoints).is_some()
                && unit.get_power(PowerType::ComboPoints) != 0
            {
                unit.set_power(PowerType::ComboPoints, 0);
                cleared_cp = true;
            }
        }
        if cleared_cp {
            outcome.packets.push(PendingControlPacketLikeCpp {
                recipient_guid: guid,
                realm_connection: false,
                bytes: PowerUpdate {
                    guid,
                    powers: vec![(0, PowerType::ComboPoints as u8)],
                }
                .to_bytes(),
            });
        }
        if had_arbiter || prev_team != 0 {
            let bytes = build_duel_fields_values_update_bytes_like_cpp(
                guid,
                map_id,
                had_arbiter.then_some(ObjectGuid::EMPTY),
                (prev_team != 0).then_some(0),
            );
            enqueue_instance_packet_to_recipients(&mut outcome.packets, &observers, bytes);
        }
    }

    outcome.completed = true;
    outcome.loser_guid = loser_guid;
    outcome.winner_guid = opponent_guid;
    outcome.complete_type = Some(complete_type);
    outcome
}

mod session_ops;
pub use session_ops::{
    award_duel_won_criteria_from_core_like_cpp,
    complete_pending_melee_duel_knockout_from_core_like_cpp,
    complete_player_duel_from_core_like_cpp, tick_player_duel_from_core_like_cpp,
};
