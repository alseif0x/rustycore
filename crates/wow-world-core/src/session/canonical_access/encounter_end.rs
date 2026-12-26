// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Shared C++ `Unit::AtStartOfEncounter` (`Unit.cpp:514-532`), `Unit::AtEndOfEncounter`
//! (`Unit.cpp:534-553`), and `Battleground::RemovePlayerAtLeave` (`Battleground.cpp:864-866`)
//! aura/scene/cooldown cleanup helpers (`L15`/`L16`/`#48`).

use wow_data::spell::aura_types::SPELL_AURA_PLAY_SCENE;
use wow_data::{DifficultyStore, SpellStore};
use wow_entities::Player;
use wow_packet::ServerPacket;
use wow_packet::packets::misc::{AuraInfoLikeCpp, AuraUpdate};
use wow_packet::packets::spell::ClearCooldowns;
use wow_packet::packets::world_services::CancelScene;

use crate::session::state::HubRef;

/// C++ `SpellAuraInterruptFlags2::StartOfEncounter` (`SpellDefines.h:122`).
pub const SPELL_AURA_INTERRUPT_FLAGS2_START_OF_ENCOUNTER_LIKE_CPP: u32 = 0x0000_0100;
/// C++ `SpellAuraInterruptFlags2::StartOfDungeonEncounter` (`SpellDefines.h:137`).
pub const SPELL_AURA_INTERRUPT_FLAGS2_START_OF_DUNGEON_ENCOUNTER_LIKE_CPP: u32 = 0x0080_0000;
/// C++ `PROC_FLAG_ENCOUNTER_START` (`SpellMgr.h:180`).
pub const PROC_FLAG_ENCOUNTER_START_LIKE_CPP: u32 = 0x1000_0000;

const END_OF_ENCOUNTER_AURA_FLAG2: u32 = 0x0000_0200; // SpellDefines.h:123
const LEAVE_BG_AURA_FLAG2: u32 = 0x0000_2000; // SpellDefines.h:127
const END_OF_DUNGEON_ENCOUNTER_AURA_FLAG2: u32 = 0x0100_0000; // SpellDefines.h:138
const RESET_COOLDOWN_ON_ENCOUNTER_END_ATTR10: u32 = 0x0000_2000; // SharedDefines.h:814

/// Outcome of C++ `Unit::AtStartOfEncounter` (`Unit.cpp:514-532`) for one canonical `Player`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EncounterStartPlayerOutcomeLikeCpp {
    pub packets: Vec<Vec<u8>>,
    pub removed_aura_count: usize,
    pub proc_flag_encounter_start_fired: bool,
}

fn remove_encounter_auras(
    player: &mut Player,
    flags2_mask: u32,
    map_difficulty: u8,
    spell_store: Option<&SpellStore>,
    difficulty_store: Option<&DifficultyStore>,
) -> (Vec<Vec<u8>>, usize) {
    let pg = player.guid();
    let auras = &player.unit().subsystems().auras;
    let mut visible_slots: Vec<u8> = auras
        .runtime_applications_like_cpp()
        .values()
        .filter(|a| a.aura_interrupt_flags2 & flags2_mask != 0)
        .map(|a| a.slot)
        .collect();
    visible_slots.sort_unstable();
    let applied_refs: Vec<_> = auras
        .aura_interrupt_flags
        .iter()
        .filter(|&(_, &(_, f2))| f2 & flags2_mask != 0)
        .map(|(&aref, _)| aref)
        .collect();

    let mut cleared_auras = Vec::new();
    let mut removed_auras: Vec<(i32, u8, u32)> = Vec::new();
    let mut removed_aura_count = 0usize;
    for slot in visible_slots {
        if let Some(aura) = player.remove_player_visible_aura_like_cpp(slot) {
            cleared_auras.push(AuraInfoLikeCpp {
                slot,
                aura_data: None,
            });
            removed_auras.push((aura.spell_id, aura.difficulty_id, aura.effect_mask));
            removed_aura_count += 1;
        }
    }
    let auras_mut = &mut player.unit_mut().subsystems_mut().auras;
    for aref in applied_refs {
        if auras_mut.remove_applied(aref) {
            removed_aura_count += 1;
            if let Ok(spell_id) = i32::try_from(aref.spell_id) {
                removed_auras.push((spell_id, map_difficulty, aref.effect_mask));
            }
        }
    }

    let mut packets: Vec<Vec<u8>> = Vec::new();
    if !cleared_auras.is_empty() {
        packets.push(
            AuraUpdate {
                unit_guid: pg,
                update_all: false,
                auras: cleared_auras,
            }
            .to_bytes(),
        );
    }
    let Some(store) = spell_store else {
        return (packets, removed_aura_count);
    };
    // C++ `AuraEffect::HandlePlayScene` removal (`SpellAuraEffects.cpp:6121-6122`):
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
                let scenes = &mut player.gameplay_state_mut().scenes;
                for sid in scenes.cancel_by_scene_id_like_cpp(scene_id) {
                    packets.push(
                        CancelScene {
                            scene_instance_id: sid as i32,
                        }
                        .to_bytes(),
                    );
                }
            }
        }
    }
    (packets, removed_aura_count)
}

/// C++ `Unit::AtStartOfEncounter` (`Unit.cpp:514-532`): returns `AuraUpdate`/`CancelScene`
/// packets for emission outside locks and records whether `PROC_FLAG_ENCOUNTER_START` fires.
#[must_use]
pub fn apply_at_start_of_encounter_to_player_like_cpp(
    player: &mut Player,
    is_dungeon_encounter: bool,
    map_difficulty: u8,
    spell_store: Option<&SpellStore>,
    difficulty_store: Option<&DifficultyStore>,
) -> EncounterStartPlayerOutcomeLikeCpp {
    let mut mask = SPELL_AURA_INTERRUPT_FLAGS2_START_OF_ENCOUNTER_LIKE_CPP;
    if is_dungeon_encounter {
        mask |= SPELL_AURA_INTERRUPT_FLAGS2_START_OF_DUNGEON_ENCOUNTER_LIKE_CPP;
    }
    let (packets, removed_aura_count) =
        remove_encounter_auras(player, mask, map_difficulty, spell_store, difficulty_store);
    EncounterStartPlayerOutcomeLikeCpp {
        packets,
        removed_aura_count,
        proc_flag_encounter_start_fired: player.unit().is_alive(),
    }
}

/// C++ `Unit::AtEndOfEncounter` (`Unit.cpp:534-553`, `Battleground.cpp:866`): returns ordered
/// `AuraUpdate` -> `CancelScene` -> `ClearCooldowns` packets for emission outside locks.
#[must_use]
pub fn apply_at_end_of_encounter_to_player_like_cpp(
    player: &mut Player,
    is_dungeon_encounter: bool,
    extra_interrupt_flags2: u32,
    map_difficulty: u8,
    spell_store: Option<&SpellStore>,
    difficulty_store: Option<&DifficultyStore>,
) -> Vec<Vec<u8>> {
    let mut mask = END_OF_ENCOUNTER_AURA_FLAG2 | extra_interrupt_flags2;
    if is_dungeon_encounter {
        mask |= END_OF_DUNGEON_ENCOUNTER_AURA_FLAG2;
    }
    let (mut packets, _) =
        remove_encounter_auras(player, mask, map_difficulty, spell_store, difficulty_store);
    let Some(store) = spell_store else {
        return packets;
    };
    let history = &mut player.unit_mut().subsystems_mut().spells.history;
    let mut cd_ids: Vec<u32> = history
        .cooldowns
        .keys()
        .copied()
        .filter(|&id| {
            store.has_attribute10_like_cpp(id as i32, RESET_COOLDOWN_ON_ENCOUNTER_END_ATTR10)
        })
        .collect();
    cd_ids.sort_unstable();
    let cleared_ids: Vec<i32> = cd_ids
        .into_iter()
        .filter(|&id| history.clear_cooldown(id))
        .map(|id| id as i32)
        .collect();
    if !cleared_ids.is_empty() {
        packets.push(
            ClearCooldowns {
                spell_ids: cleared_ids,
                is_pet: false,
            }
            .to_bytes(),
        );
    }
    packets
}

/// C++ `Battleground::RemovePlayerAtLeave` (`Battleground.cpp:864-866`) encounter cleanup,
/// emitting packets strictly after dropping `MapManager`.
pub fn apply_battleground_leave_encounter_cleanup_like_cpp(hub: HubRef<'_>) {
    let sp = hub.catalogs.spell_store().map(AsRef::as_ref);
    let df = hub.catalogs.difficulty_store().map(AsRef::as_ref);
    let md = hub.core.current_map_difficulty_id_like_cpp();
    let packets = hub
        .core
        .with_owned_player_mut_like_cpp(|p| {
            apply_at_end_of_encounter_to_player_like_cpp(p, false, LEAVE_BG_AURA_FLAG2, md, sp, df)
        })
        .unwrap_or_default();
    for bytes in packets {
        hub.core.send_raw_packet(&bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    use wow_constants::{DeathState, ServerOpcodes};
    use wow_core::ObjectGuid;
    use wow_entities::{AppliedAuraRef, AuraApplicationLikeCpp, Player};

    const START_ENC: u32 = SPELL_AURA_INTERRUPT_FLAGS2_START_OF_ENCOUNTER_LIKE_CPP;
    const START_DUNGEON: u32 = SPELL_AURA_INTERRUPT_FLAGS2_START_OF_DUNGEON_ENCOUNTER_LIKE_CPP;

    fn mk_player(low_id: i64) -> (ObjectGuid, Player) {
        let guid = ObjectGuid::create_player(1, low_id);
        let mut player = Player::new(Some(1), false);
        player.unit_mut().world_mut().object_mut().create(guid);
        (guid, player)
    }

    fn add_visible(p: &mut Player, g: ObjectGuid, slot: u8, spell_id: i32, f2: u32) {
        p.insert_player_visible_aura_like_cpp(AuraApplicationLikeCpp {
            spell_id,
            difficulty_id: 0,
            caster_guid: g,
            slot,
            duration_total: 60_000,
            duration_remaining: 60_000,
            stack_count: 1,
            aura_flags: 1,
            effect_mask: 1,
            aura_interrupt_flags: 0,
            aura_interrupt_flags2: f2,
            represented_effect: None,
            represented_amount: 0,
            represented_effect_amounts: Vec::new(),
            represented_misc_value: None,
            represented_multiplier: 1.0,
            applied_at: Instant::now(),
        });
    }

    fn add_applied(p: &mut Player, g: ObjectGuid, slot: u8, id: u32, f2: u32) -> AppliedAuraRef {
        let aref = AppliedAuraRef::new(id, g, slot, 1);
        let auras = &mut p.unit_mut().subsystems_mut().auras;
        auras.add_applied(aref);
        auras.aura_interrupt_flags.insert(aref, (0, f2));
        aref
    }

    fn has_vis(p: &Player, slot: u8) -> bool {
        p.unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp()
            .contains_key(&slot)
    }

    fn assert_aura_update(pkts: &[Vec<u8>]) {
        assert_eq!(pkts.len(), 1);
        let op = u16::from_le_bytes([pkts[0][0], pkts[0][1]]);
        assert_eq!(op, ServerOpcodes::AuraUpdate as u16);
    }

    #[test]
    fn dungeon_encounter_start_removes_both_flags_emits_aura_update_and_fires_proc_when_alive() {
        assert_eq!(PROC_FLAG_ENCOUNTER_START_LIKE_CPP, 0x1000_0000);
        let (guid, mut p) = mk_player(23_801);
        add_visible(&mut p, guid, 0, 70_001, START_ENC);
        add_visible(&mut p, guid, 1, 70_002, START_DUNGEON);
        add_visible(&mut p, guid, 2, 70_003, 0);
        let applied_dungeon = add_applied(&mut p, guid, 3, 70_004, START_DUNGEON);
        let applied_keep = add_applied(&mut p, guid, 4, 70_005, 0);

        let out = apply_at_start_of_encounter_to_player_like_cpp(&mut p, true, 0, None, None);
        assert!(out.proc_flag_encounter_start_fired && out.removed_aura_count == 3);
        assert_aura_update(&out.packets);
        assert!(!has_vis(&p, 0) && !has_vis(&p, 1) && has_vis(&p, 2));
        let auras = &p.unit().subsystems().auras;
        assert!(!auras.has_applied(applied_dungeon) && auras.has_applied(applied_keep));
    }

    #[test]
    fn non_dungeon_encounter_start_removes_start_of_encounter_only() {
        let (guid, mut p) = mk_player(23_802);
        add_visible(&mut p, guid, 0, 70_011, START_ENC);
        add_visible(&mut p, guid, 1, 70_012, START_DUNGEON);
        let applied_dungeon = add_applied(&mut p, guid, 2, 70_013, START_DUNGEON);

        let out = apply_at_start_of_encounter_to_player_like_cpp(&mut p, false, 0, None, None);
        assert!(out.proc_flag_encounter_start_fired && out.removed_aura_count == 1);
        assert_aura_update(&out.packets);
        assert!(!has_vis(&p, 0) && has_vis(&p, 1));
        assert!(p.unit().subsystems().auras.has_applied(applied_dungeon));
    }

    #[test]
    fn dead_player_encounter_start_removes_auras_without_firing_proc() {
        let (guid, mut p) = mk_player(23_803);
        p.unit_mut().set_death_state(DeathState::Dead);
        add_visible(&mut p, guid, 0, 70_021, START_ENC);
        add_visible(&mut p, guid, 1, 70_022, START_DUNGEON);

        let out = apply_at_start_of_encounter_to_player_like_cpp(&mut p, true, 0, None, None);
        assert!(!out.proc_flag_encounter_start_fired && out.removed_aura_count == 2);
        assert_aura_update(&out.packets);
        assert!(!has_vis(&p, 0) && !has_vis(&p, 1));
    }
}
