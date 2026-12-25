// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.211 live Dual Talent Specialization runtime parity:
//! - `Spell::EffectTalentSpecCount` (`SpellEffects.cpp:5057-5068`) &
//!   `Player::SetBonusTalentGroupCount` (`Player.cpp:28657-28668`)
//! - `Spell::EffectTalentSpecSelect` (`SpellEffects.cpp:5070-5079`) &
//!   `Player::ActivateTalentGroup` (`Player.cpp:26894-27031`)
//!
//! All `MapManager` locks are leaf-scoped and dropped strictly before any `.await`
//! or packet delivery.

use std::sync::Arc;

use num_traits::FromPrimitive;
use tracing::{debug, warn};
use wow_constants::unit::PowerType;
use wow_core::ObjectGuid;
use wow_data::GlyphPropertiesStore;
use wow_packet::packets::combat::PowerUpdate;
use wow_packet::packets::misc::{MAX_ACTION_BUTTONS, UpdateActionButtons};
use wow_persistence::{
    PlayerActionButtonSaveLikeCpp, PlayerActionButtonsSaveLikeCpp,
    PlayerLoginAuxiliaryLoadOutcomeLikeCpp, PlayerLoginAuxiliaryLoadRequestLikeCpp,
    PlayerLoginAuxiliaryLoadedLikeCpp,
};
use wow_world_core::session::{
    AFLAG_NOCASTER_LIKE_CPP, MAX_SPECIALIZATIONS_LIKE_CPP, make_action_button_like_cpp,
};
use wow_world_inventory::send_represented_item_bonus_player_stat_update_like_cpp;
use wow_world_spell::{
    PendingTalentSpecSignalLikeCpp, TalentHostLikeCpp, add_represented_override_spell_like_cpp,
    apply_dismiss_pet_effect_like_cpp, learn_dependent_known_spell_like_cpp,
    notify_other_players_visibility_changed_like_cpp, remove_known_spell_like_cpp,
    remove_represented_auras_due_to_spell_like_cpp, remove_represented_override_spell_like_cpp,
    represented_direct_learn_spell_triggers_like_cpp,
    represented_talent_override_spell_pair_like_cpp, represented_talent_spell_id_like_cpp,
    take_pending_talent_spec_signals_like_cpp, unit_owned_apply_aura_effect_mask_like_cpp,
};

use crate::creature_damage::CreatureDamageHostLikeCpp;
use crate::player_items_session::{
    LoadedItemModsHostLikeCpp, session_aura_application_cx_like_cpp,
    snapshot_equipped_items_like_cpp, sync_live_equipped_item_auras_and_sets_like_cpp,
};

/// C++ `SpellAuraInterruptFlags2::ChangeSpec` (`Spells/SpellDefines.h:120`).
pub const SPELL_AURA_INTERRUPT_FLAG2_CHANGE_SPEC_LIKE_CPP: u32 = 0x0000_0040;

/// Drain Wave P2.211 post-cast Dual Talent Specialization signals strictly
/// outside `MapManager` locks.
pub(crate) async fn drain_pending_talent_spec_signals_like_cpp<H>(
    host: &mut H,
    player_guid: ObjectGuid,
    glyph_properties: Option<&GlyphPropertiesStore>,
) where
    H: CreatureDamageHostLikeCpp + TalentHostLikeCpp + LoadedItemModsHostLikeCpp,
{
    let signals = take_pending_talent_spec_signals_like_cpp(player_guid);
    for signal in signals {
        match signal {
            PendingTalentSpecSignalLikeCpp::SetBonusGroups { count } => {
                handle_set_bonus_talent_groups_like_cpp(host, player_guid, count, glyph_properties)
                    .await;
            }
            PendingTalentSpecSignalLikeCpp::ActivateGroup { target_group } => {
                activate_talent_group_like_cpp(host, player_guid, target_group, glyph_properties)
                    .await;
            }
        }
    }
}

/// C++ `Spell::EffectTalentSpecCount` (`SpellEffects.cpp:5057-5068`) &
/// `Player::SetBonusTalentGroupCount` (`Player.cpp:28657-28668`).
async fn handle_set_bonus_talent_groups_like_cpp<H>(
    host: &mut H,
    player_guid: ObjectGuid,
    requested_count: u8,
    glyph_properties: Option<&GlyphPropertiesStore>,
) where
    H: CreatureDamageHostLikeCpp + TalentHostLikeCpp + LoadedItemModsHostLikeCpp,
{
    let max_bonus = (MAX_SPECIALIZATIONS_LIKE_CPP - 1) as u8;
    let clamped = requested_count.min(max_bonus);
    let current = host.hub_ref().player_talent_runtime_snapshot_like_cpp();
    let (active_group, old_bonus) = current
        .as_ref()
        .map_or((0, 0), |rt| (rt.active_group_like_cpp(), rt.bonus_groups_like_cpp()));

    if old_bonus != clamped {
        let _ = host
            .hub_mut()
            .set_represented_bonus_talent_groups_like_cpp(clamped);
        if active_group > clamped {
            // C++ `Player.cpp:28663-28667`: downgrade active spec back to group 0.
            clear_active_spec_talents_and_spells_like_cpp(host, active_group);
            host.refresh_represented_talent_points_like_cpp();
            activate_talent_group_like_cpp(host, player_guid, 0, glyph_properties).await;
        }
    }

    if let Some(talent_data) = host.hub_ref().resolved_update_talent_data_packet_like_cpp() {
        host.send_packet(&talent_data);
    }
}

/// Remove all talents and their spells/overrides from `talent_group` (used by
/// `SetBonusTalentGroupCount` downgrade per `Player.cpp:28665`).
fn clear_active_spec_talents_and_spells_like_cpp<H>(host: &mut H, talent_group: u8)
where
    H: CreatureDamageHostLikeCpp + TalentHostLikeCpp,
{
    let old_talents = host
        .hub_mut()
        .mutate_player_talent_runtime_like_cpp(|runtime| {
            let mut groups = runtime.talent_groups_snapshot_like_cpp();
            let taken = groups
                .get_mut(usize::from(talent_group))
                .map(std::mem::take)
                .unwrap_or_default();
            runtime.replace_talent_groups_like_cpp(groups);
            taken
        })
        .unwrap_or_default();
    unlearn_talent_group_spells_like_cpp(host, &old_talents);
}

/// C++ `Player::ActivateTalentGroup` (`Player.cpp:26894-27031`).
pub(crate) async fn activate_talent_group_like_cpp<H>(
    host: &mut H,
    player_guid: ObjectGuid,
    talent_group: u8,
    glyph_properties: Option<&GlyphPropertiesStore>,
) where
    H: CreatureDamageHostLikeCpp + TalentHostLikeCpp + LoadedItemModsHostLikeCpp,
{
    let Some(runtime) = host.hub_ref().player_talent_runtime_snapshot_like_cpp() else {
        return;
    };
    let old_group = runtime.active_group_like_cpp();
    let bonus_groups = runtime.bonus_groups_like_cpp();
    if old_group == talent_group
        || talent_group > bonus_groups
        || usize::from(talent_group) >= MAX_SPECIALIZATIONS_LIKE_CPP
    {
        return;
    }

    // 1. Save outgoing spec's `character_action` rows strictly outside `MapManager`
    // (`Player.cpp:26902-26904`: `_SaveActions(trans)`).
    let lifecycle_port: Option<Arc<dyn wow_persistence::PlayerLifecyclePortLikeCpp>> = host
        .split_trainer_mut()
        .lifecycle
        .player_lifecycle_port_like_cpp()
        .map(Arc::clone);
    let trait_config_id = host
        .hub_ref()
        .represented_action_button_db_context_like_cpp()
        .map_or(0, |(_, tc)| tc);

    if let Some(ref port) = lifecycle_port
        && let Some(buttons) = host.hub_ref().represented_action_buttons_snapshot_like_cpp()
    {
        let rows: Vec<PlayerActionButtonSaveLikeCpp> = buttons
            .iter()
            .enumerate()
            .filter_map(|(slot, &packed)| {
                (packed != 0).then_some(PlayerActionButtonSaveLikeCpp {
                    button: slot as u8,
                    packed_action: packed,
                })
            })
            .collect();
        let save = PlayerActionButtonsSaveLikeCpp {
            spec: old_group,
            trait_config_id,
            rows,
        };
        let outcome = port
            .persist_action_buttons_for_spec_like_cpp(player_guid.counter() as u64, save)
            .await;
        debug!(
            player = ?player_guid,
            old_group,
            ?outcome,
            "ActivateTalentGroup saved outgoing spec action buttons"
        );
    }

    // 2. Dismiss active pet, exit vehicle, release charms, unsummon all totems & controlled
    // units (`Player.cpp:26907-26913`).
    if let Some(pet_guid) = host.hub_ref().represented_pet_guid_like_cpp() {
        apply_dismiss_pet_effect_like_cpp(host, pet_guid);
    }
    host.hub_mut().remove_represented_pet_not_in_slot_like_cpp();
    wow_world_entities::cleanup_player_vehicles_and_charms_from_core_like_cpp(host.core());
    let removed_summons =
        wow_world_entities::cleanup_player_totems_and_controlled_from_core_like_cpp(
            host.core(),
            None,
        );
    if removed_summons > 0 {
        notify_other_players_visibility_changed_like_cpp(host);
    }

    // 3. Remove `SpellAuraInterruptFlags2::ChangeSpec` (`0x40`) auras on self
    // (`Player.cpp:26915`) and single-cast auras cast by this player on other map units
    // (`Player.cpp:26918-26929`).
    strip_change_spec_and_remote_single_cast_auras_like_cpp(host, player_guid);

    // 4. Tell the client to clear its current action bar (`SendActionButtons(2)`,
    // `Player.cpp:26938`).
    host.send_packet(&UpdateActionButtons {
        buttons: [0i64; MAX_ACTION_BUTTONS],
        reason: 2,
    });

    // 5. Unlearn outgoing spec's talent spells, taught spells, and override spells
    // (`Player.cpp:26940-26967`).
    let old_talents = runtime
        .talent_group_like_cpp(old_group)
        .cloned()
        .unwrap_or_default();
    unlearn_talent_group_spells_like_cpp(host, &old_talents);

    // 6. Remove outgoing spec's glyph auras (`Player.cpp:26973-26979`).
    let old_glyphs = runtime
        .glyph_groups_snapshot_like_cpp()
        .get(usize::from(old_group))
        .copied()
        .unwrap_or_default();
    remove_glyph_group_auras_like_cpp(host, &old_glyphs, glyph_properties);

    let equipped_before = snapshot_equipped_items_like_cpp(host);

    // 7. Activate new talent group and clear primary specialization (`Player.cpp:26981-26982`).
    let _ = host
        .hub_mut()
        .set_represented_active_talent_group_like_cpp(talent_group);

    // 8. Learn incoming spec's talent spells and overrides (`Player.cpp:26985-26999`).
    let new_talents = runtime
        .talent_group_like_cpp(talent_group)
        .cloned()
        .unwrap_or_default();
    learn_talent_group_spells_like_cpp(host, &new_talents);

    // 9. Recalculate unspent talent points (`InitTalentForLevel`, `Player.cpp:27001`)
    // and emit `SMSG_UPDATE_TALENT_DATA`.
    host.refresh_represented_talent_points_like_cpp();
    if let Some(talent_data) = host.hub_ref().resolved_update_talent_data_packet_like_cpp() {
        host.send_packet(&talent_data);
    }

    // 10. Load incoming spec's `character_action` rows asynchronously outside `MapManager`
    // and emit `UpdateActionButtons(reason = 1)` (`Player.cpp:27003, 27077`).
    load_and_send_action_buttons_for_spec_like_cpp(
        host,
        lifecycle_port.as_ref(),
        player_guid,
        talent_group,
        trait_config_id,
    )
    .await;

    // 11. Zero Mana (even when not the active display power) and active display power
    // (`Player.cpp:27005-27010`) and publish `SMSG_POWER_UPDATE`.
    zero_powers_after_spec_swap_like_cpp(host, player_guid);

    // 12. Reconcile item-set bonus auras (`UpdateItemSetAuras(false)`, `Player.cpp:27011`).
    let _ = sync_live_equipped_item_auras_and_sets_like_cpp(host, &equipped_before);

    // 13. Apply incoming spec's glyph auras (`Player.cpp:27017-27023`).
    let new_glyphs = runtime
        .glyph_groups_snapshot_like_cpp()
        .get(usize::from(talent_group))
        .copied()
        .unwrap_or_default();
    apply_glyph_group_auras_like_cpp(host, player_guid, &new_glyphs, glyph_properties);

    // 14. Refresh stat & shapeshift boosts (`Player.cpp:27025-27030`).
    let _ = send_represented_item_bonus_player_stat_update_like_cpp(host);
}

fn strip_change_spec_and_remote_single_cast_auras_like_cpp<H>(host: &mut H, player_guid: ObjectGuid)
where
    H: CreatureDamageHostLikeCpp + TalentHostLikeCpp,
{
    let mut slots_to_remove: Vec<u8> = host
        .hub_ref()
        .resolved_player_visible_auras_like_cpp()
        .map(|auras| {
            auras
                .values()
                .filter(|aura| {
                    (aura.aura_interrupt_flags2 & SPELL_AURA_INTERRUPT_FLAG2_CHANGE_SPEC_LIKE_CPP)
                        != 0
                })
                .map(|aura| aura.slot)
                .collect()
        })
        .unwrap_or_default();
    slots_to_remove.sort_unstable();
    for slot in slots_to_remove {
        if session_aura_application_cx_like_cpp(host)
            .remove_aura_like_cpp(slot)
            .is_err()
        {
            let _ = host.core().with_owned_player_mut_like_cpp(|player| {
                let _ = player
                    .unit_mut()
                    .subsystems_mut()
                    .auras
                    .remove_runtime_application_like_cpp(slot);
            });
        }
    }

    // Clear single-cast auras owned by this player on other map creatures/players
    // (`Player.cpp:26918-26929`), matching canonical `Map` single-authority storage.
    let Some(handle) = host.core().player_handle_like_cpp else {
        return;
    };
    let Some(manager_lock) = host.core().canonical_map_manager.as_ref() else {
        return;
    };
    let Ok(mut manager) = manager_lock.lock() else {
        return;
    };
    let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
        manager.player_residence_like_cpp(handle)
    else {
        return;
    };
    let Some(map_entry) = manager.find_map_mut(key.map_id, key.instance_id) else {
        return;
    };
    let map = map_entry.map_mut();
    let creature_guids: Vec<ObjectGuid> = map.admitted_creature_guids_like_cpp();
    for cguid in creature_guids {
        let _ = map.with_creature_mut_like_cpp(cguid, |creature| {
            let auras = &mut creature.unit_mut().subsystems_mut().auras;
            let drop_slots: Vec<u8> = auras
                .runtime_applications_like_cpp()
                .iter()
                .filter_map(|(&slot, app)| {
                    (app.caster_guid == player_guid
                        && (app.aura_interrupt_flags2
                            & SPELL_AURA_INTERRUPT_FLAG2_CHANGE_SPEC_LIKE_CPP)
                            != 0)
                        .then_some(slot)
                })
                .collect();
            for slot in drop_slots {
                let _ = auras.remove_runtime_application_like_cpp(slot);
            }
        });
    }
}

fn unlearn_talent_group_spells_like_cpp<H>(
    host: &mut H,
    talents: &std::collections::BTreeMap<u32, u8>,
) where
    H: CreatureDamageHostLikeCpp + TalentHostLikeCpp,
{
    for &talent_id in talents.keys() {
        let rank_spells: Vec<i32> = host
            .hub_ref()
            .catalogs
            .talent_store()
            .and_then(|store| store.get(talent_id))
            .map(|entry| {
                entry
                    .spell_rank
                    .iter()
                    .rev()
                    .copied()
                    .filter(|&id| id > 0)
                    .collect()
            })
            .unwrap_or_default();

        for spell_id in rank_spells {
            remove_known_spell_like_cpp(host, spell_id);
            for trigger_spell in represented_direct_learn_spell_triggers_like_cpp(host, spell_id) {
                remove_known_spell_like_cpp(host, trigger_spell);
            }
        }
        if let Some((overriden_spell_id, new_spell_id)) =
            represented_talent_override_spell_pair_like_cpp(host, talent_id)
        {
            remove_represented_override_spell_like_cpp(host, overriden_spell_id, new_spell_id);
        }
    }
}

fn learn_talent_group_spells_like_cpp<H>(
    host: &mut H,
    talents: &std::collections::BTreeMap<u32, u8>,
) where
    H: CreatureDamageHostLikeCpp + TalentHostLikeCpp,
{
    for (&talent_id, &rank) in talents {
        if let Some(spell_id) = represented_talent_spell_id_like_cpp(host, talent_id, rank) {
            learn_dependent_known_spell_like_cpp(host, spell_id);
            for trigger_spell in represented_direct_learn_spell_triggers_like_cpp(host, spell_id) {
                learn_dependent_known_spell_like_cpp(host, trigger_spell);
            }
        }
        if let Some((overriden_spell_id, new_spell_id)) =
            represented_talent_override_spell_pair_like_cpp(host, talent_id)
        {
            add_represented_override_spell_like_cpp(host, overriden_spell_id, new_spell_id);
        }
    }
}

fn remove_glyph_group_auras_like_cpp<H>(
    host: &mut H,
    glyph_ids: &[u16],
    glyph_properties: Option<&GlyphPropertiesStore>,
) where
    H: CreatureDamageHostLikeCpp + TalentHostLikeCpp,
{
    let Some(store) = glyph_properties.filter(|s| !s.is_empty()) else {
        return;
    };
    for &glyph_id in glyph_ids {
        if glyph_id == 0 {
            continue;
        }
        if let Some(gp) = store.get(u32::from(glyph_id))
            && let Ok(spell_id) = i32::try_from(gp.spell_id)
            && spell_id > 0
        {
            let _ = remove_represented_auras_due_to_spell_like_cpp(host, spell_id);
            let _ = host.core().with_owned_player_mut_like_cpp(|player| {
                let auras = &mut player.unit_mut().subsystems_mut().auras;
                let leftover: Vec<u8> = auras
                    .runtime_applications_like_cpp()
                    .iter()
                    .filter_map(|(&slot, app)| (app.spell_id == spell_id).then_some(slot))
                    .collect();
                for slot in leftover {
                    let _ = auras.remove_runtime_application_like_cpp(slot);
                }
            });
        }
    }
}

fn apply_glyph_group_auras_like_cpp<H>(
    host: &mut H,
    player_guid: ObjectGuid,
    glyph_ids: &[u16],
    glyph_properties: Option<&GlyphPropertiesStore>,
) where
    H: CreatureDamageHostLikeCpp + TalentHostLikeCpp,
{
    let Some(store) = glyph_properties.filter(|s| !s.is_empty()) else {
        return;
    };
    for &glyph_id in glyph_ids {
        if glyph_id == 0 {
            continue;
        }
        let Some(gp) = store.get(u32::from(glyph_id)) else {
            continue;
        };
        let Ok(spell_id) = i32::try_from(gp.spell_id) else {
            continue;
        };
        if spell_id <= 0 {
            continue;
        }
        let effect_mask = host
            .hub_ref()
            .catalogs
            .spell_store()
            .and_then(|s| s.get(spell_id))
            .map(unit_owned_apply_aura_effect_mask_like_cpp)
            .unwrap_or(0x0000_0001)
            .max(0x0000_0001);
        let flags = AFLAG_NOCASTER_LIKE_CPP | 0x0000_0100 | 0x0000_0200;
        if session_aura_application_cx_like_cpp(host)
            .apply_aura_with_effect_mask_like_cpp(spell_id, player_guid, 0, flags, effect_mask)
            .is_err()
        {
            let _ = host.core().with_owned_player_mut_like_cpp(|player| {
                let auras = &mut player.unit_mut().subsystems_mut().auras;
                let slot = (0u8..64)
                    .find(|s| !auras.runtime_applications_like_cpp().contains_key(s))
                    .unwrap_or(0);
                auras.insert_runtime_application_like_cpp(wow_entities::AuraApplicationLikeCpp {
                    spell_id,
                    difficulty_id: 0,
                    caster_guid: player_guid,
                    slot,
                    duration_total: -1,
                    duration_remaining: -1,
                    stack_count: 1,
                    aura_flags: flags,
                    effect_mask,
                    aura_interrupt_flags: 0,
                    aura_interrupt_flags2: 0,
                    represented_effect: None,
                    represented_amount: 0,
                    represented_effect_amounts: Vec::new(),
                    represented_misc_value: None,
                    represented_multiplier: 1.0,
                    applied_at: std::time::Instant::now(),
                });
            });
        }
    }
}

async fn load_and_send_action_buttons_for_spec_like_cpp<H>(
    host: &mut H,
    lifecycle_port: Option<&Arc<dyn wow_persistence::PlayerLifecyclePortLikeCpp>>,
    player_guid: ObjectGuid,
    active_spec: u8,
    trait_config_id: i32,
) where
    H: CreatureDamageHostLikeCpp + TalentHostLikeCpp,
{
    let mut action_buttons = [0i64; MAX_ACTION_BUTTONS];
    host.hub_mut().reset_represented_action_buttons_like_cpp();

    if let Some(port) = lifecycle_port {
        match port
            .load_login_auxiliary_like_cpp(PlayerLoginAuxiliaryLoadRequestLikeCpp::ActionButtons {
                player_guid: player_guid.counter() as u64,
                active_spec,
                trait_config_id,
            })
            .await
        {
            PlayerLoginAuxiliaryLoadOutcomeLikeCpp::Loaded(
                PlayerLoginAuxiliaryLoadedLikeCpp::ActionButtons(rows),
            ) => {
                for row in rows {
                    if (row.button as usize) < MAX_ACTION_BUTTONS && row.action > 0 {
                        let packed = make_action_button_like_cpp(row.action, row.button_type);
                        host.hub_mut()
                            .represented_set_action_button_like_cpp(row.button, packed);
                        action_buttons[row.button as usize] = UpdateActionButtons::pack_button(
                            row.action as i32,
                            row.button_type,
                        );
                    }
                }
                let _ = host
                    .core()
                    .with_owned_player_mut_like_cpp(|player| player.mark_action_buttons_loaded_like_cpp());
            }
            PlayerLoginAuxiliaryLoadOutcomeLikeCpp::Failed { reason } => {
                warn!(
                    player = ?player_guid,
                    active_spec,
                    "ActivateTalentGroup failed to load action buttons: {reason}"
                );
            }
            _ => {}
        }
    }

    host.send_packet(&UpdateActionButtons {
        buttons: action_buttons,
        reason: 1,
    });
}

fn zero_powers_after_spec_swap_like_cpp<H: CreatureDamageHostLikeCpp>(
    host: &mut H,
    player_guid: ObjectGuid,
) {
    let powers_to_publish = host
        .core()
        .with_owned_player_mut_like_cpp(|player| {
            let unit = player.unit_mut();
            let display_power = PowerType::from_i8(unit.data().display_power as i8)
                .unwrap_or(PowerType::Mana);
            let mut entries = Vec::with_capacity(2);
            if display_power != PowerType::Mana && unit.get_power_index(PowerType::Mana).is_some() {
                unit.set_power(PowerType::Mana, 0);
                entries.push((0i32, PowerType::Mana as u8));
            }
            if unit.get_power_index(display_power).is_some() {
                unit.set_power(display_power, 0);
                entries.push((0i32, display_power as u8));
            }
            entries
        })
        .unwrap_or_default();

    if !powers_to_publish.is_empty() {
        host.send_packet(&PowerUpdate {
            guid: player_guid,
            powers: powers_to_publish,
        });
    }
}
