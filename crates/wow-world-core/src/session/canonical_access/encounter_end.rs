// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Shared C++ `Unit::AtEndOfEncounter` (`Unit.cpp:534-553`) and
//! `Battleground::RemovePlayerAtLeave` (`Battleground.cpp:864-866`) aura/scene/cooldown
//! cleanup helper (`L15`/`L16`/`#48`).

use wow_data::spell::aura_types::SPELL_AURA_PLAY_SCENE;
use wow_data::{DifficultyStore, SpellStore};
use wow_entities::Player;
use wow_packet::ServerPacket;
use wow_packet::packets::misc::{AuraInfoLikeCpp, AuraUpdate};
use wow_packet::packets::spell::ClearCooldowns;
use wow_packet::packets::world_services::CancelScene;

use crate::session::state::HubRef;

/// C++ `SpellAuraInterruptFlags2::EndOfEncounter` (`SpellDefines.h:123`).
const END_OF_ENCOUNTER_AURA_FLAG2_LIKE_CPP: u32 = 0x0000_0200;
/// C++ `SpellAuraInterruptFlags2::LeaveArenaOrBattleground` (`SpellDefines.h:127`).
const LEAVE_ARENA_OR_BATTLEGROUND_AURA_FLAG2_LIKE_CPP: u32 = 0x0000_2000;
/// C++ `SpellAuraInterruptFlags2::EndOfDungeonEncounter` (`SpellDefines.h:138`).
const END_OF_DUNGEON_ENCOUNTER_AURA_FLAG2_LIKE_CPP: u32 = 0x0100_0000;
/// C++ `SPELL_ATTR10_RESET_COOLDOWN_ON_ENCOUNTER_END` (`SharedDefines.h:814`).
const SPELL_ATTR10_RESET_COOLDOWN_ON_ENCOUNTER_END_LIKE_CPP: u32 = 0x0000_2000;

/// Execute C++ `Unit::AtEndOfEncounter` (`Unit.cpp:534-553`) plus optional extra
/// `SpellAuraInterruptFlags2` (e.g. `LeaveArenaOrBattleground` per `Battleground.cpp:866`)
/// against one canonical `Player`, returning ordered `CONNECTION_TYPE_INSTANCE` packets
/// (`AuraUpdate` -> `CancelScene` -> `ClearCooldowns`) for emission strictly outside locks.
#[must_use]
pub fn apply_at_end_of_encounter_to_player_like_cpp(
    player: &mut Player,
    is_dungeon_encounter: bool,
    extra_interrupt_flags2: u32,
    map_difficulty: u8,
    spell_store: Option<&SpellStore>,
    difficulty_store: Option<&DifficultyStore>,
) -> Vec<Vec<u8>> {
    let pg = player.guid();
    let flags2_mask = END_OF_ENCOUNTER_AURA_FLAG2_LIKE_CPP
        | extra_interrupt_flags2
        | if is_dungeon_encounter {
            END_OF_DUNGEON_ENCOUNTER_AURA_FLAG2_LIKE_CPP
        } else {
            0
        };

    let mut visible_slots: Vec<u8> = player
        .unit()
        .subsystems()
        .auras
        .runtime_applications_like_cpp()
        .values()
        .filter(|a| a.aura_interrupt_flags2 & flags2_mask != 0)
        .map(|a| a.slot)
        .collect();
    visible_slots.sort_unstable();
    let mut cleared_slots = Vec::new();
    let mut removed_auras: Vec<(i32, u8, u32)> = Vec::new();
    for slot in visible_slots {
        if let Some(aura) = player.remove_player_visible_aura_like_cpp(slot) {
            cleared_slots.push(slot);
            removed_auras.push((aura.spell_id, aura.difficulty_id, aura.effect_mask));
        }
    }
    let applied_refs: Vec<_> = player
        .unit()
        .subsystems()
        .auras
        .aura_interrupt_flags
        .iter()
        .filter(|&(_, &(_, f2))| f2 & flags2_mask != 0)
        .map(|(&aref, _)| aref)
        .collect();
    for aref in applied_refs {
        if player.unit_mut().subsystems_mut().auras.remove_applied(aref)
            && let Ok(spell_id) = i32::try_from(aref.spell_id)
        {
            removed_auras.push((spell_id, map_difficulty, aref.effect_mask));
        }
    }

    let mut packets: Vec<Vec<u8>> = Vec::new();
    if !cleared_slots.is_empty() {
        packets.push(
            AuraUpdate {
                unit_guid: pg,
                update_all: false,
                auras: cleared_slots
                    .into_iter()
                    .map(|slot| AuraInfoLikeCpp {
                        slot,
                        aura_data: None,
                    })
                    .collect(),
            }
            .to_bytes(),
        );
    }
    if let Some(store) = spell_store {
        // C++ `AuraEffect::HandlePlayScene` removal (`SpellAuraEffects.cpp:6121-6122`):
        // cancel scenes owned by removed `SPELL_AURA_PLAY_SCENE` auras after `AuraUpdate`.
        let mut cancelled_scene_ids = Vec::new();
        for (spell_id, diff_id, effect_mask) in removed_auras {
            let Some(effects) = store
                .effects_for_difficulty_like_cpp(spell_id, diff_id, difficulty_store)
                .filter(|e| !e.is_empty())
                .or_else(|| store.get(spell_id).map(|i| i.effects.as_slice()))
            else {
                continue;
            };
            for eff in effects {
                if eff.effect_aura == SPELL_AURA_PLAY_SCENE
                    && 1u32
                        .checked_shl(eff.effect_index)
                        .is_some_and(|bit| effect_mask & bit != 0)
                    && let Ok(scene_id) = u32::try_from(eff.effect_misc_value_1)
                    && scene_id > 0
                    && !cancelled_scene_ids.contains(&scene_id)
                {
                    cancelled_scene_ids.push(scene_id);
                    for scene_instance_id in player
                        .gameplay_state_mut()
                        .scenes
                        .cancel_by_scene_id_like_cpp(scene_id)
                    {
                        packets.push(
                            CancelScene {
                                scene_instance_id: scene_instance_id as i32,
                            }
                            .to_bytes(),
                        );
                    }
                }
            }
        }
        let mut cd_ids: Vec<u32> = player
            .unit()
            .subsystems()
            .spells
            .history
            .cooldowns
            .keys()
            .copied()
            .filter(|&id| {
                store.has_attribute10_like_cpp(
                    id as i32,
                    SPELL_ATTR10_RESET_COOLDOWN_ON_ENCOUNTER_END_LIKE_CPP,
                )
            })
            .collect();
        cd_ids.sort_unstable();
        let mut cleared_ids = Vec::new();
        for id in cd_ids {
            if player.unit_mut().subsystems_mut().spells.history.clear_cooldown(id) {
                cleared_ids.push(id as i32);
            }
        }
        if !cleared_ids.is_empty() {
            packets.push(
                ClearCooldowns {
                    spell_ids: cleared_ids,
                    is_pet: false,
                }
                .to_bytes(),
            );
        }
    }
    packets
}

/// Execute C++ `Battleground::RemovePlayerAtLeave` (`Battleground.cpp:864-866`)
/// `AtEndOfEncounter(EncounterType::Battleground)` + `LeaveArenaOrBattleground` cleanup
/// on the session's canonical `Player` and emit packets strictly after dropping `MapManager`.
pub fn apply_battleground_leave_encounter_cleanup_like_cpp(hub: HubRef<'_>) {
    let spell_store = hub.catalogs.spell_store().map(AsRef::as_ref);
    let difficulty_store = hub.catalogs.difficulty_store().map(AsRef::as_ref);
    let map_difficulty = hub.core.current_map_difficulty_id_like_cpp();
    let packets = hub
        .core
        .with_owned_player_mut_like_cpp(|player| {
            apply_at_end_of_encounter_to_player_like_cpp(
                player,
                false,
                LEAVE_ARENA_OR_BATTLEGROUND_AURA_FLAG2_LIKE_CPP,
                map_difficulty,
                spell_store,
                difficulty_store,
            )
        })
        .unwrap_or_default();
    for bytes in packets {
        hub.core.send_raw_packet(&bytes);
    }
}
