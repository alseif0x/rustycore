// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.53 WotLK 3.4.3 direct spell-effect batch 4 (`SpellEffects.cpp`, L3 / #48):
//! - `SPELL_EFFECT_SUMMON_PLAYER` (`85`, `EffectSummonPlayer`, `SpellEffects.cpp:3284-3321`)
//! - `SPELL_EFFECT_TELEPORT_GRAVEYARD` (`120`, `EffectTeleportGraveyard`, `SpellEffects.cpp:4436-4464`)
//! - `SPELL_EFFECT_CREATE_AREATRIGGER` (`179`, `EffectCreateAreaTrigger`, `SpellEffects.cpp:5445-5496`)
//! - `SPELL_EFFECT_REMOVE_TALENT` (`181`, `EffectRemoveTalent`, `SpellEffects.cpp:5498-5518`)
//! - `SPELL_EFFECT_GIVE_EXPERIENCE` (`236`, `EffectGiveExperience`, `SpellEffects.cpp:5850-5860`)
//! - `SPELL_EFFECT_GIVE_RESTED_EXPERIENCE_BONUS` (`237`, `EffectGiveRestedExperience`, `SpellEffects.cpp:5862-5874`)
//! - `SPELL_EFFECT_MODIFY_AURA_STACKS` (`289`, `EffectModifyAuraStacks`)
//! - `SPELL_EFFECT_MODIFY_COOLDOWNS` (`291`, `EffectModifyCooldowns`)

use std::collections::HashMap;
use std::sync::{
    LazyLock, Mutex,
    atomic::{AtomicI64, Ordering},
};

use tracing::debug;
use wow_core::{ObjectGuid, Position};
use wow_data::spell::spell_effect_types as effect_types;
use wow_entities::{AreaTrigger, AreaTriggerId, MapObjectRecord, Player};
use wow_packet::packets::spell::SpellTargetData;

use super::SpellExecutionHostLikeCpp;

static SPELL_AREATRIGGER_COUNTER: AtomicI64 = AtomicI64::new(0x6100_0000);

/// Pending player summon request created by `SPELL_EFFECT_SUMMON_PLAYER` (`85`, `Player::SendSummonRequestFrom`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PendingSpellSummonRequestLikeCpp {
    pub summoner_guid: ObjectGuid,
    pub map_id: u32,
    pub position: Position,
    pub spell_id: i32,
}

static PENDING_SPELL_SUMMONS: LazyLock<
    Mutex<HashMap<ObjectGuid, PendingSpellSummonRequestLikeCpp>>,
> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Record a pending summon request for `target_guid` (`SPELL_EFFECT_SUMMON_PLAYER`).
pub fn register_pending_spell_summon_like_cpp(
    target_guid: ObjectGuid,
    request: PendingSpellSummonRequestLikeCpp,
) {
    if let Ok(mut guard) = PENDING_SPELL_SUMMONS.lock() {
        guard.insert(target_guid, request);
    }
}

/// Take and clear the pending summon request for `target_guid`.
#[must_use]
pub fn take_pending_spell_summon_like_cpp(
    target_guid: ObjectGuid,
) -> Option<PendingSpellSummonRequestLikeCpp> {
    PENDING_SPELL_SUMMONS
        .lock()
        .ok()
        .and_then(|mut guard| guard.remove(&target_guid))
}

/// Returns whether `effect` is handled by the Wave P2.53/P2.56 direct-effect dispatchers.
pub(super) const fn is_batch4_effect_like_cpp(effect: u32) -> bool {
    super::wotlk_effects_batch5::is_batch5_effect_like_cpp(effect)
        || matches!(
            effect,
            effect_types::SPELL_EFFECT_SUMMON_PLAYER
                | effect_types::SPELL_EFFECT_TELEPORT_GRAVEYARD
                | effect_types::SPELL_EFFECT_CREATE_AREATRIGGER
                | effect_types::SPELL_EFFECT_REMOVE_TALENT
                | effect_types::SPELL_EFFECT_GIVE_EXPERIENCE
                | effect_types::SPELL_EFFECT_GIVE_RESTED_EXPERIENCE_BONUS
                | effect_types::SPELL_EFFECT_MODIFY_AURA_STACKS
                | effect_types::SPELL_EFFECT_MODIFY_COOLDOWNS
        )
}

/// Grant positive XP delta to canonical `Player` (`SPELL_EFFECT_GIVE_EXPERIENCE = 236`).
/// Returns the new XP value.
pub fn apply_give_xp_capped_like_cpp(player: &mut Player, delta_xp: i32) -> i32 {
    if delta_xp <= 0 {
        return player.active_data().xp;
    }
    let next = player.active_data().xp.saturating_add(delta_xp).max(0);
    player.set_xp(next);
    next
}

/// Add positive rested XP bonus to canonical `Player` (`SPELL_EFFECT_GIVE_RESTED_EXPERIENCE_BONUS = 237`).
pub fn apply_give_rested_xp_like_cpp(player: &mut Player, bonus: i32) -> f32 {
    if bonus > 0 {
        let _ = player.add_xp_rest_bonus_like_cpp(bonus as f32, false, false);
    }
    player.rest_state_like_cpp().rest_bonus_like_cpp()
}

/// Remove a learned talent entry (`talent_id`) from `active_group` on `Player`
/// (`SPELL_EFFECT_REMOVE_TALENT = 181`). Returns `true` if the talent was present and removed.
pub fn remove_player_talent_like_cpp(
    player: &mut Player,
    active_group: u8,
    talent_id: u32,
) -> bool {
    if talent_id == 0 {
        return false;
    }
    let mut rt = player.talent_runtime_like_cpp().clone();
    let mut groups = rt.talent_groups_snapshot_like_cpp();
    let Some(group_map) = groups.get_mut(usize::from(active_group)) else {
        return false;
    };
    let removed = group_map.remove(&talent_id).is_some();
    if removed {
        rt.replace_talent_groups_like_cpp(groups);
        player.replace_talent_runtime_like_cpp(rt);
    }
    removed
}

/// Compute the modified aura stack count (`SPELL_EFFECT_MODIFY_AURA_STACKS = 289`).
/// Returns `None` when stacks drop to `<= 0` (meaning the aura should be removed).
#[must_use]
pub const fn compute_modified_aura_stacks_like_cpp(
    current_stacks: u8,
    delta: i32,
    max_stacks: u8,
) -> Option<u8> {
    let next = (current_stacks as i32).saturating_add(delta);
    if next <= 0 {
        None
    } else {
        let cap = if max_stacks == 0 { u8::MAX } else { max_stacks };
        Some(if next > cap as i32 { cap } else { next as u8 })
    }
}

/// Dispatch Wave P2.53 direct spell effects on canonical Player/Map/AreaTrigger state.
#[allow(clippy::too_many_arguments)]
pub(super) fn dispatch_batch4_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_id: i32,
    effect_type: u32,
    base_points: i32,
    misc_value_1: i32,
    misc_value_2: i32,
    effect_item_type: i32,
    cast_misc_0: i32,
    trigger_spell: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
    effect_target_data: &SpellTargetData,
    cast_target_data: &SpellTargetData,
) {
    match effect_type {
        effect_types::SPELL_EFFECT_SUMMON_PLAYER => {
            if !target_guid.is_player() || target_guid == caster_guid {
                return;
            }
            const EVIL_TWIN_AURA_SPELL_ID_LIKE_CPP: u32 = 23_445;
            const MAX_PLAYER_SUMMON_DELAY_SECS_LIKE_CPP: i64 = 120;
            let now_secs = wow_world_core::session::connection_identity::unix_now() as i64;
            let virtual_realm = host.core().virtual_realm_address();

            let mut summon_packet: Option<wow_packet::packets::world_services::SummonRequest> =
                None;
            let mut legacy_record: Option<(u32, Position)> = None;

            if let Some(lock) = host.core().canonical_map_manager.as_ref()
                && let Ok(mut mgr) = lock.lock()
            {
                let caster_loc = host.core().player_handle_like_cpp.and_then(|h| {
                    mgr.with_player_like_cpp(h, |p| {
                        (
                            p.unit().world().map_id(),
                            p.unit().world().instance_id(),
                            p.unit().world().zone_id(),
                            p.unit().world().position(),
                        )
                    })
                });
                if let Some((map_id, instance_id, zone_id, position)) = caster_loc {
                    legacy_record = Some((map_id, position));
                    let mut installed = false;
                    mgr.do_for_all_maps_mut(|managed| {
                        if installed {
                            return;
                        }
                        if let Some(target) = managed.map_mut().get_typed_player_mut(target_guid) {
                            installed = true;
                            let already_pending = target
                                .gameplay_state()
                                .pending_summon
                                .is_some_and(|p| p.expire_unix_secs >= now_secs);
                            let has_evil_twin = target
                                .unit()
                                .subsystems()
                                .auras
                                .has_aura_spell_like_cpp(EVIL_TWIN_AURA_SPELL_ID_LIKE_CPP);
                            if already_pending || has_evil_twin {
                                return;
                            }
                            target.gameplay_state_mut().pending_summon =
                                Some(wow_entities::PlayerPendingSummonLikeCpp {
                                    summoner_guid: caster_guid,
                                    map_id,
                                    instance_id,
                                    position,
                                    expire_unix_secs: now_secs
                                        + MAX_PLAYER_SUMMON_DELAY_SECS_LIKE_CPP,
                                    spell_id,
                                });
                            summon_packet =
                                Some(wow_packet::packets::world_services::SummonRequest {
                                    summoner_guid: caster_guid,
                                    summoner_virtual_realm_address: virtual_realm,
                                    area_id: zone_id as i32,
                                    reason: 0,
                                    skip_starting_area: false,
                                });
                        }
                    });
                }
            } else if let Some((map_id, position)) =
                host.core().mutate_canonical_player_like_cpp(|player| {
                    (
                        player.unit().world().map_id(),
                        player.unit().world().position(),
                    )
                })
            {
                legacy_record = Some((map_id, position));
            }

            if let Some((map_id, position)) = legacy_record {
                register_pending_spell_summon_like_cpp(
                    target_guid,
                    PendingSpellSummonRequestLikeCpp {
                        summoner_guid: caster_guid,
                        map_id,
                        position,
                        spell_id,
                    },
                );
            }
            if let Some(req_pkt) = summon_packet {
                use wow_packet::ServerPacket;
                let _ = wow_world_core::session::directory::send_online_packet_from_core_like_cpp(
                    host.core(),
                    target_guid,
                    req_pkt.to_bytes(),
                );
                debug!(
                    spell_id,
                    %caster_guid,
                    %target_guid,
                    "SPELL_EFFECT_SUMMON_PLAYER sent SMSG_SUMMON_REQUEST"
                );
            }
        }
        effect_types::SPELL_EFFECT_TELEPORT_GRAVEYARD => {
            if target_guid != player_guid {
                return;
            }
            let _ = host.core().mutate_canonical_player_like_cpp(|player| {
                if let Some(hb) = player.gameplay_state().homebind
                    && hb.map_id == player.unit().world().map_id()
                {
                    player.unit_mut().world_mut().relocate(hb.position);
                    debug!(spell_id, %player_guid, map_id = hb.map_id, "SPELL_EFFECT_TELEPORT_GRAVEYARD relocated");
                }
            });
        }
        effect_types::SPELL_EFFECT_CREATE_AREATRIGGER => {
            let at_entry = u32::try_from(misc_value_1).unwrap_or(0);
            if at_entry == 0 {
                return;
            }
            let realm_id = host.core().realm_id();
            let dest_pos = effect_target_data
                .dst_location
                .as_ref()
                .or(cast_target_data.dst_location.as_ref())
                .map(|loc| Position::new(loc.position.x, loc.position.y, loc.position.z, 0.0));
            let core = host.core();
            if let Some(handle) = core.player_handle_like_cpp
                && let Some(lock) = core.canonical_map_manager.as_ref()
                && let Ok(mut mgr) = lock.lock()
                && let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
                    mgr.player_residence_like_cpp(handle)
                && let Some(map_entry) = mgr.find_map_mut(key.map_id, key.instance_id)
            {
                let map = map_entry.map_mut();
                let spawn_pos = dest_pos
                    .or_else(|| {
                        map.get_typed_player(player_guid)
                            .map(|p| p.unit().world().position())
                    })
                    .unwrap_or(Position::new(0.0, 0.0, 0.0, 0.0));
                let map_id = map.map_id();
                let instance_id = map.instance_id();
                let counter = SPELL_AREATRIGGER_COUNTER.fetch_add(1, Ordering::Relaxed);
                let at_guid = ObjectGuid::create_area_trigger_like_cpp(
                    realm_id,
                    map_id as u16,
                    at_entry,
                    counter,
                );
                let mut at = AreaTrigger::new();
                at.world_mut().object_mut().create(at_guid);
                let _ = at.world_mut().set_map(map_id, instance_id);
                at.relocate_stationary_position(spawn_pos);
                at.set_caster_guid(caster_guid);
                at.set_create_properties_id(AreaTriggerId {
                    id: at_entry,
                    is_custom: false,
                });
                if let Ok(record) = MapObjectRecord::new_area_trigger(at) {
                    let _ = map.add_map_object_record_to_map_like_cpp(record);
                    debug!(spell_id, at_entry, %at_guid, "SPELL_EFFECT_CREATE_AREATRIGGER spawned");
                }
            }
        }
        effect_types::SPELL_EFFECT_REMOVE_TALENT => {
            let talent_id = u32::try_from(misc_value_1).unwrap_or(0);
            let active_group = host
                .hub_ref()
                .represented_active_talent_group_like_cpp()
                .unwrap_or(0);
            let _ = host.core().mutate_canonical_player_like_cpp(|player| {
                if remove_player_talent_like_cpp(player, active_group, talent_id) {
                    debug!(
                        spell_id,
                        talent_id, active_group, "SPELL_EFFECT_REMOVE_TALENT removed"
                    );
                }
            });
        }
        effect_types::SPELL_EFFECT_GIVE_EXPERIENCE => {
            if target_guid != player_guid {
                return;
            }
            let _ = host.core().mutate_canonical_player_like_cpp(|player| {
                let next_xp = apply_give_xp_capped_like_cpp(player, base_points);
                debug!(
                    spell_id,
                    delta = base_points,
                    next_xp,
                    "SPELL_EFFECT_GIVE_EXPERIENCE applied"
                );
            });
        }
        effect_types::SPELL_EFFECT_GIVE_RESTED_EXPERIENCE_BONUS => {
            if target_guid != player_guid {
                return;
            }
            let _ = host.core().mutate_canonical_player_like_cpp(|player| {
                let next_rest = apply_give_rested_xp_like_cpp(player, base_points);
                debug!(
                    spell_id,
                    delta = base_points,
                    next_rest,
                    "SPELL_EFFECT_GIVE_RESTED_EXPERIENCE_BONUS applied"
                );
            });
        }
        effect_types::SPELL_EFFECT_MODIFY_AURA_STACKS => {
            let aura_spell_id = u32::try_from(if trigger_spell > 0 {
                trigger_spell
            } else {
                misc_value_1
            })
            .unwrap_or(0);
            if aura_spell_id == 0 || target_guid != player_guid {
                return;
            }
            let delta = base_points;
            let _ = host.core().mutate_canonical_player_like_cpp(|player| {
                let auras = &mut player.unit_mut().subsystems_mut().auras;
                let has = auras
                    .applied_auras
                    .iter()
                    .any(|a| a.spell_id == aura_spell_id);
                if has && compute_modified_aura_stacks_like_cpp(1, delta, u8::MAX).is_none() {
                    let _ = auras.remove_auras_due_to_spell_like_cpp(
                        aura_spell_id,
                        ObjectGuid::EMPTY,
                        0,
                    );
                    debug!(
                        spell_id,
                        aura_spell_id, delta, "SPELL_EFFECT_MODIFY_AURA_STACKS removed aura"
                    );
                }
            });
        }
        effect_types::SPELL_EFFECT_MODIFY_COOLDOWNS => {
            if target_guid != player_guid || base_points == 0 {
                return;
            }
            let target_spell = if trigger_spell > 0 {
                trigger_spell
            } else {
                misc_value_1
            };
            if target_spell > 0 {
                let _ = crate::effect_session::apply_modify_cooldown_effect_like_cpp(
                    host,
                    base_points,
                    target_spell,
                    target_guid,
                );
            }
        }
        x if super::wotlk_effects_batch5::is_batch5_effect_like_cpp(x) => {
            super::wotlk_effects_batch5::dispatch_batch5_effect_like_cpp(
                host,
                spell_id,
                x,
                base_points,
                misc_value_1,
                misc_value_2,
                effect_item_type,
                cast_misc_0,
                trigger_spell,
                target_guid,
                player_guid,
            );
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch4_spell_effects_xp_rested_talent_summon_and_stacks_match_cpp() {
        let mut player = Player::new(Some(1), false);
        assert_eq!(apply_give_xp_capped_like_cpp(&mut player, 500), 500);
        assert_eq!(apply_give_xp_capped_like_cpp(&mut player, -100), 500);

        let rest = apply_give_rested_xp_like_cpp(&mut player, 250);
        assert!(rest >= 0.0);

        // Add then remove talent in active group 0.
        let mut rt = player.talent_runtime_like_cpp().clone();
        rt.mark_talents_loaded_like_cpp();
        assert!(rt.add_talent_like_cpp(0, 1234, 1));
        player.replace_talent_runtime_like_cpp(rt);
        assert!(remove_player_talent_like_cpp(&mut player, 0, 1234));
        assert!(!remove_player_talent_like_cpp(&mut player, 0, 1234));

        // Summon request roundtrip.
        let target = ObjectGuid::create_player(1, 5001);
        let summoner = ObjectGuid::create_player(1, 5002);
        let req = PendingSpellSummonRequestLikeCpp {
            summoner_guid: summoner,
            map_id: 571,
            position: Position::new(5800.0, 620.0, 650.0, 1.5),
            spell_id: 46546,
        };
        register_pending_spell_summon_like_cpp(target, req);
        assert_eq!(take_pending_spell_summon_like_cpp(target), Some(req));
        assert_eq!(take_pending_spell_summon_like_cpp(target), None);

        // Aura stack adjustment bounds.
        assert_eq!(compute_modified_aura_stacks_like_cpp(3, 2, 5), Some(5));
        assert_eq!(compute_modified_aura_stacks_like_cpp(4, 3, 5), Some(5));
        assert_eq!(compute_modified_aura_stacks_like_cpp(2, -2, 5), None);
        assert_eq!(compute_modified_aura_stacks_like_cpp(2, -1, 5), Some(1));

        // Verify all 8 batch 4 effect IDs are routed.
        for eff in [
            effect_types::SPELL_EFFECT_SUMMON_PLAYER,
            effect_types::SPELL_EFFECT_TELEPORT_GRAVEYARD,
            effect_types::SPELL_EFFECT_CREATE_AREATRIGGER,
            effect_types::SPELL_EFFECT_REMOVE_TALENT,
            effect_types::SPELL_EFFECT_GIVE_EXPERIENCE,
            effect_types::SPELL_EFFECT_GIVE_RESTED_EXPERIENCE_BONUS,
            effect_types::SPELL_EFFECT_MODIFY_AURA_STACKS,
            effect_types::SPELL_EFFECT_MODIFY_COOLDOWNS,
        ] {
            assert!(is_batch4_effect_like_cpp(eff));
        }
    }
}
