// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Outer session consumers for deferred Batch 5–7 spell signals
//! (`take_and_classify_spell_batch_signals_like_cpp`, `L3` / `#48`).
//!
//! Runs strictly outside `MapManager` and batch-signal queue locks after direct
//! spell effects finish executing in `execution_effects.rs`.
//!
//! Consumed ready signals:
//! - Batch 5: `UpdatePlayerPhase` (peer notification + local visibility refresh),
//!   `EnableBattlePets` (`PLAYER_FLAGS_PET_BATTLES_UNLOCKED` + slot 0 unlock),
//!   `HealBattlePetsPct` (`try_heal_battle_pets_pct_like_cpp` + `BattlePetUpdates`),
//!   `ApplyEnchantIllusion` (`ItemModifier::EnchantIllusionAllSpecs` on owned item).
//! - Batch 6: `SummonRafFriend` (triggers `trigger_spell` onto player target),
//!   `CastActionButton` (`ActionButton` `ACTION_BUTTON_SPELL` + `HasSpell` +
//!   `!HasCooldown` + `SPELL_ATTR7_CAN_BE_MULTI_CAST`).
//! - Batch 7: `PlayScene`, `PlaySceneScriptPackage` (validated against scene catalogs,
//!   allocated on `Player::gameplay_state_mut().scenes`, emits `PlayScene` / queues
//!   `_delayedScenes`, dispatches `SceneScript(Start)`), and `JumpCharge`
//!   (relocates caster toward target + broadcasts `MonsterMove`).
//!
//! Bounded signals requiring external DB COMMIT fences or unrepresented subsystems
//! (e.g. `UnlockGuildVaultTab`, random/heirloom item creation, quest choice,
//! conversation, trait tree config) are re-queued untouched for outer owners.

use std::sync::atomic::{AtomicU32, Ordering};

use wow_constants::{ChatMsg, ItemModifier};
use wow_core::{ObjectGuid, Position};
use wow_entities::{
    DelayedPlaySceneLikeCpp, SCENE_FLAG_IGNORE_TRANSPORT_LIKE_CPP, SpellCastMetadata,
};
use wow_packet::ServerPacket;
use wow_packet::packets::chat::{ChatMsg as PacketChatMsg, ChatPkt};
use wow_packet::packets::misc::{BattlePetUpdates, PetBattleSlotUpdates};
use wow_packet::packets::movement::MonsterMove;
use wow_packet::packets::spell::SpellTargetData;
use wow_packet::packets::world_services::PlayScene;
use wow_world_core::session::{
    SceneScriptCatalogViewLikeCpp, SceneScriptEventKindLikeCpp, SceneScriptEventLikeCpp,
    SessionState, dispatch_scene_script_event_like_cpp, global_scene_script_registry_like_cpp,
};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;

use super::SpellExecutionHostLikeCpp;
use super::class_effects::{
    apply_trigger_spell_effect_like_cpp, read_unit_pos_and_radius, relocate_unit_on_current_map,
};
use super::wotlk_effects_batch5::{SpellBatch5SignalLikeCpp, push_spell_batch5_signal_like_cpp};
use super::wotlk_effects_batch6::{SpellBatch6SignalLikeCpp, push_spell_batch6_signal_like_cpp};
use super::wotlk_effects_batch7::{
    SpellBatch7SignalLikeCpp, push_spell_batch7_signal_like_cpp,
    take_and_classify_spell_batch_signals_like_cpp,
};

/// C++ `PLAYER_FLAGS_PET_BATTLES_UNLOCKED` (`Player.h:448`).
pub const PLAYER_FLAGS_PET_BATTLES_UNLOCKED_LIKE_CPP: u32 = 0x0100_0000;
/// C++ `SPELL_ATTR7_CAN_BE_MULTI_CAST` (`SharedDefines.h:695`).
const SPELL_ATTR7_CAN_BE_MULTI_CAST_LIKE_CPP: u32 = 0x0000_0020;
/// C++ `ACTION_BUTTON_SPELL` (`Player.h`).
const ACTION_BUTTON_SPELL_LIKE_CPP: u8 = 0;

static NEXT_JUMP_CHARGE_SPLINE_ID: AtomicU32 = AtomicU32::new(700_000);

fn to_packet_chat_msg_like_cpp(msg: ChatMsg) -> PacketChatMsg {
    match msg {
        ChatMsg::System => PacketChatMsg::System,
        ChatMsg::Say => PacketChatMsg::Say,
        ChatMsg::Party => PacketChatMsg::Party,
        ChatMsg::Raid => PacketChatMsg::Raid,
        ChatMsg::Guild => PacketChatMsg::Guild,
        ChatMsg::Officer => PacketChatMsg::Officer,
        ChatMsg::Yell => PacketChatMsg::Yell,
        ChatMsg::Whisper => PacketChatMsg::Whisper,
        ChatMsg::WhisperForeign => PacketChatMsg::WhisperForeign,
        ChatMsg::WhisperInform => PacketChatMsg::WhisperInform,
        ChatMsg::Emote => PacketChatMsg::Emote,
        ChatMsg::TextEmote => PacketChatMsg::TextEmote,
        ChatMsg::MonsterSay => PacketChatMsg::MonsterSay,
        ChatMsg::MonsterParty => PacketChatMsg::MonsterParty,
        ChatMsg::MonsterYell => PacketChatMsg::MonsterYell,
        ChatMsg::MonsterWhisper => PacketChatMsg::MonsterWhisper,
        ChatMsg::MonsterEmote => PacketChatMsg::MonsterEmote,
        ChatMsg::Channel => PacketChatMsg::Channel,
        ChatMsg::RaidLeader => PacketChatMsg::RaidLeader,
        ChatMsg::RaidWarning => PacketChatMsg::RaidWarning,
        ChatMsg::RaidBossEmote => PacketChatMsg::RaidBossEmote,
        ChatMsg::RaidBossWhisper => PacketChatMsg::RaidBossWhisper,
        _ => PacketChatMsg::MonsterSay,
    }
}

/// C++ `Spell::EffectSendChatMessage` (`SpellEffects.cpp:5798-5813`) ->
/// `Unit::Talk` (`Unit.cpp:13470-13481`) with `CreatureTextMgr::GetRangeForChatType`.
/// Runs strictly outside `MapManager` and batch-signal queue locks.
fn consume_send_chat_broadcast_text_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    caster_guid: ObjectGuid,
    player_guid: ObjectGuid,
    broadcast_text_id: u32,
    chat_type: u8,
    target_guid: ObjectGuid,
) {
    let Some(bct_store) = host.hub_ref().catalogs.broadcast_text_store.as_deref() else {
        return;
    };
    let Some(bct) = bct_store.get(broadcast_text_id) else {
        return;
    };
    let bct_locales = host
        .hub_ref()
        .catalogs
        .broadcast_text_locale_store
        .as_deref();
    let msg_type = ChatMsg::from_u8_like_cpp(chat_type).unwrap_or(ChatMsg::Say);
    let packet_msg_type = to_packet_chat_msg_like_cpp(msg_type);
    let language = u32::try_from(bct.language_id).unwrap_or(0);
    let range = wow_data::CreatureTextStoreLikeCpp::range_for_chat_type_like_cpp(
        msg_type, 25.0, 300.0, 25.0,
    );

    let sender_name = host.hub_ref().player_name_like_cpp().unwrap_or_default();
    let Some((sender_gender, sender_pos)) = host.core().with_owned_player_like_cpp(|player| {
        (player.gender_like_cpp(), player.unit().world().position())
    }) else {
        return;
    };
    let map_key = host.core().current_canonical_player_map_key_like_cpp();
    let virtual_realm = host.core().virtual_realm_address();
    let self_locale = host.core().session_locale_name_like_cpp();

    let resolve_text = |locale: &str| {
        let loc = if locale.is_empty() { "enUS" } else { locale };
        wow_data::resolve_broadcast_text_value_like_cpp(
            broadcast_text_id,
            loc,
            sender_gender,
            Some(bct_store),
            bct_locales,
        )
    };

    let recipients =
        wow_world_core::session::directory::online_who_players_from_core_like_cpp(host.core());

    let is_whisper = matches!(
        msg_type,
        ChatMsg::MonsterWhisper | ChatMsg::RaidBossWhisper | ChatMsg::Whisper
    );
    if is_whisper {
        if target_guid == player_guid || target_guid.is_empty() {
            host.core().send_packet(&ChatPkt {
                msg_type: packet_msg_type,
                language,
                sender_guid: caster_guid,
                sender_name: sender_name.clone(),
                target_guid: player_guid,
                target_name: sender_name,
                prefix: String::new(),
                channel: String::new(),
                text: resolve_text(self_locale),
                virtual_realm,
            });
        } else if let Some(recipient) = recipients.iter().find(|r| r.guid == target_guid) {
            let pkt = ChatPkt {
                msg_type: packet_msg_type,
                language,
                sender_guid: caster_guid,
                sender_name,
                target_guid: recipient.guid,
                target_name: recipient.name.clone(),
                prefix: String::new(),
                channel: String::new(),
                text: resolve_text(&recipient.locale),
                virtual_realm,
            };
            let _ = wow_world_core::session::directory::send_online_packet_from_core_like_cpp(
                host.core(),
                recipient.guid,
                pkt.to_bytes(),
            );
        }
        return;
    }

    let target_name = if target_guid == player_guid {
        sender_name.clone()
    } else {
        recipients
            .iter()
            .find(|r| r.guid == target_guid)
            .map(|r| r.name.clone())
            .unwrap_or_default()
    };
    host.core().send_packet(&ChatPkt {
        msg_type: packet_msg_type,
        language,
        sender_guid: caster_guid,
        sender_name: sender_name.clone(),
        target_guid,
        target_name: target_name.clone(),
        prefix: String::new(),
        channel: String::new(),
        text: resolve_text(self_locale),
        virtual_realm,
    });

    let Some(key) = map_key else {
        return;
    };
    let Ok(map_id) = u16::try_from(key.map_id) else {
        return;
    };
    let range_sq = range * range;
    for recipient in &recipients {
        if !recipient.is_in_world
            || recipient.guid == player_guid
            || recipient.map_id != map_id
            || recipient.instance_id != key.instance_id
            || recipient.position.distance_sq(&sender_pos) > range_sq
        {
            continue;
        }
        let pkt = ChatPkt {
            msg_type: packet_msg_type,
            language,
            sender_guid: caster_guid,
            sender_name: sender_name.clone(),
            target_guid,
            target_name: target_name.clone(),
            prefix: String::new(),
            channel: String::new(),
            text: resolve_text(&recipient.locale),
            virtual_realm,
        };
        let _ = wow_world_core::session::directory::send_online_packet_from_core_like_cpp(
            host.core(),
            recipient.guid,
            pkt.to_bytes(),
        );
    }
}

fn next_jump_charge_spline_id() -> u32 {
    NEXT_JUMP_CHARGE_SPLINE_ID.fetch_add(1, Ordering::Relaxed)
}

fn play_scene_on_session_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    player_guid: ObjectGuid,
    scene_id: u32,
    playback_flags: u32,
    scene_package_id: u32,
    encrypted: bool,
    script_id: u32,
) {
    let send_now = host.core().state == SessionState::LoggedIn;
    let allocated = host.core().with_owned_player_mut_like_cpp(|player| {
        let pos = player.unit().world().position();
        let on_vehicle_unit = player.unit().subsystems().vehicle.vehicle_guid.is_some();
        let gs = player.gameplay_state_mut();
        let on_vehicle = on_vehicle_unit
            || gs.vehicle_seat_flags.is_some()
            || gs.vehicle_seat_id.is_some()
            || gs
                .transport
                .as_ref()
                .is_some_and(|t| t.vehicle_id.is_some());
        let ignore_transport = (playback_flags & SCENE_FLAG_IGNORE_TRANSPORT_LIKE_CPP) != 0;
        let transport_guid = if on_vehicle || ignore_transport {
            ObjectGuid::EMPTY
        } else {
            gs.transport.as_ref().map_or(ObjectGuid::EMPTY, |t| t.guid)
        };
        let location = [pos.x, pos.y, pos.z, pos.orientation];
        let scene_instance_id = gs.scenes.allocate_template_like_cpp(
            scene_id,
            playback_flags,
            scene_package_id,
            encrypted,
            script_id,
        );
        if send_now {
            (scene_instance_id, Some((location, transport_guid)))
        } else {
            gs.scenes.push_delayed_like_cpp(DelayedPlaySceneLikeCpp {
                scene_id,
                playback_flags,
                scene_instance_id,
                scene_script_package_id: scene_package_id,
                transport_guid,
                location,
                encrypted,
            });
            (scene_instance_id, None)
        }
    });

    let Some((scene_instance_id, send_payload)) = allocated else {
        return;
    };
    if let Some((location, transport_guid)) = send_payload {
        host.core().send_packet(&PlayScene {
            scene_id: scene_id as i32,
            playback_flags,
            scene_instance_id,
            scene_script_package_id: scene_package_id as i32,
            transport_guid,
            location,
            encrypted,
        });
    }
    let script_catalogs =
        SceneScriptCatalogViewLikeCpp::from_session_catalogs_like_cpp(host.hub_ref().catalogs);
    let _ = dispatch_scene_script_event_like_cpp(
        host.core(),
        script_catalogs,
        global_scene_script_registry_like_cpp(),
        &SceneScriptEventLikeCpp {
            kind: SceneScriptEventKindLikeCpp::Start,
            player_guid,
            scene_instance_id,
            scene_id,
            scene_package_id,
            playback_flags,
            encrypted,
            script_id,
            trigger_name: None,
        },
    );
}

/// Drain and execute ready Batch 5–7 deferred spell signals strictly outside `MapManager`
/// and batch queue locks. Bounded/unrepresented signals remain queued for outer owners.
#[allow(clippy::too_many_arguments)]
pub(super) async fn consume_deferred_spell_batch_signals_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    caster_guid: ObjectGuid,
    cast_id: ObjectGuid,
    target_data: &SpellTargetData,
    metadata: SpellCastMetadata,
    player_guid: ObjectGuid,
) {
    let plan = take_and_classify_spell_batch_signals_like_cpp(player_guid);
    if plan.is_empty() {
        return;
    }

    // 1. UpdatePlayerPhase / UpdateZoneAurasAndPhases -> peer visibility + local refresh.
    if plan.refresh_player_phase {
        crate::effect_session::notify_other_players_visibility_changed_like_cpp(host);
        host.force_update_visibility_with_catalogs_like_cpp(creature_spawn_catalogs)
            .await;
    }

    // 2. EnableBattlePets (`PLAYER_FLAGS_PET_BATTLES_UNLOCKED` + unlock slot 0).
    if plan.enable_battle_pets {
        let _ = host.core().with_owned_player_mut_like_cpp(|player| {
            player.set_player_flag(PLAYER_FLAGS_PET_BATTLES_UNLOCKED_LIKE_CPP);
        });
        let bp_owner = host
            .lifecycle()
            .battle_pet_account_attachment_like_cpp()
            .map(|att| att.owner_like_cpp().clone());
        if let Some(owner) = bp_owner {
            if let Ok(Some(slot)) = owner.try_unlock_slot_without_lease_like_cpp(0).await {
                host.core().send_packet(&PetBattleSlotUpdates {
                    slots: vec![slot],
                    auto_slotted: false,
                    new_slot: true,
                });
            }
        } else {
            #[cfg(any(test, feature = "test-fixtures"))]
            {
                let _ = host.hub_mut().battle_pet_unlock_slot_like_cpp(0);
            }
        }
    }

    // 3. HealBattlePetsPct (`BattlePetMgr::HealBattlePetsPct`).
    if !plan.heal_battle_pet_pcts.is_empty() {
        let bp_owner = host
            .lifecycle()
            .battle_pet_account_attachment_like_cpp()
            .map(|att| att.owner_like_cpp().clone());
        for pct in plan.heal_battle_pet_pcts {
            if let Some(ref owner) = bp_owner {
                if let Ok(pets) = owner.try_heal_battle_pets_pct_like_cpp(pct).await
                    && !pets.is_empty()
                {
                    host.core().send_packet(&BattlePetUpdates {
                        pets,
                        pet_added: false,
                    });
                }
            } else {
                #[cfg(any(test, feature = "test-fixtures"))]
                {
                    let _ = host.hub_mut().battle_pet_heal_battle_pets_pct_like_cpp(pct);
                }
            }
        }
    }

    // 4. Remaining Batch 5 signals (`ApplyEnchantIllusion`, `SendChatBroadcastText`).
    for sig in plan.remaining_batch5 {
        match sig {
            SpellBatch5SignalLikeCpp::ApplyEnchantIllusion {
                enchant_illusion_id,
                item_guid,
            } => {
                let resolved_guid = if item_guid.is_item() {
                    item_guid
                } else if target_data.item.is_item() {
                    target_data.item
                } else {
                    item_guid
                };
                if resolved_guid.is_item() {
                    let _ = host.core().with_owned_player_mut_like_cpp(|player| {
                        let owner = player.guid();
                        if let Some(item) = player
                            .inventory_runtime_mut_like_cpp()
                            .item_objects_mut()
                            .get_mut(&resolved_guid)
                            && item.owner_guid() == owner
                        {
                            item.set_modifier(
                                ItemModifier::EnchantIllusionAllSpecs,
                                enchant_illusion_id,
                            );
                        }
                    });
                }
            }
            SpellBatch5SignalLikeCpp::SendChatBroadcastText {
                broadcast_text_id,
                chat_type,
                target_guid,
                ..
            } => {
                consume_send_chat_broadcast_text_like_cpp(
                    host,
                    caster_guid,
                    player_guid,
                    broadcast_text_id,
                    chat_type,
                    target_guid,
                );
            }
            SpellBatch5SignalLikeCpp::PersistGlyphs => {
                if let Some(port) = host
                    .core()
                    .directory
                    .glyph_and_pet_talent_persistence
                    .as_ref()
                    .map(std::sync::Arc::clone)
                    && let Ok(guid_low) = u64::try_from(player_guid.counter())
                    && let Some(groups) = host.core().with_owned_player_like_cpp(|p| {
                        p.talent_runtime_like_cpp().glyph_groups_snapshot_like_cpp()
                    })
                {
                    let mut rows = Vec::new();
                    for (group_idx, slots) in groups.iter().enumerate() {
                        for (slot_idx, &glyph_id) in slots.iter().enumerate() {
                            if glyph_id != 0 {
                                rows.push(wow_persistence::CharacterGlyphPersistRowLikeCpp {
                                    guid_low,
                                    talent_group: group_idx as u8,
                                    glyph_slot: slot_idx as u8,
                                    glyph_id,
                                });
                            }
                        }
                    }
                    match port.save_character_glyphs_like_cpp(guid_low, rows).await {
                        wow_persistence::ArenaPetPersistenceOutcomeLikeCpp::Committed => {}
                        wow_persistence::ArenaPetPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                            reason,
                        }
                        | wow_persistence::ArenaPetPersistenceOutcomeLikeCpp::CommitOutcomeUnknown {
                            reason,
                        } => {
                            tracing::warn!(
                                guid = guid_low,
                                "ApplyGlyph character_glyphs write-through warning: {reason}"
                            );
                        }
                    }
                }
            }
            other => push_spell_batch5_signal_like_cpp(player_guid, other),
        }
    }

    // Re-queue bounded guild vault tab unlocks (`Guild::HandleBuyBankTab` DB COMMIT fence).
    for tab_index in plan.unlock_guild_vault_tabs {
        push_spell_batch6_signal_like_cpp(
            player_guid,
            SpellBatch6SignalLikeCpp::UnlockGuildVaultTab { tab_index },
        );
    }

    // 5. Remaining Batch 6 signals (`SummonRafFriend`, `CastActionButton`).
    for sig in plan.remaining_batch6 {
        match sig {
            SpellBatch6SignalLikeCpp::SummonRafFriend {
                trigger_spell,
                target_guid,
                ..
            } => {
                if target_guid.is_player() && trigger_spell > 0 {
                    let _ = apply_trigger_spell_effect_like_cpp(
                        host,
                        item_guid_generator,
                        creature_spawn_catalogs,
                        trigger_spell,
                        None,
                        caster_guid,
                        target_guid,
                        cast_id,
                        target_data,
                        metadata,
                    )
                    .await;
                }
            }
            SpellBatch6SignalLikeCpp::CastActionButton {
                start_button,
                count,
            } => {
                let end_button = start_button.saturating_add(u32::from(count));
                let spell_store = host.hub_ref().catalogs.spell_store().map(AsRef::as_ref);
                let difficulty_store = host
                    .hub_ref()
                    .catalogs
                    .difficulty_store()
                    .map(AsRef::as_ref);
                let map_difficulty_id = host.core().current_map_difficulty_id_like_cpp();
                let candidate_spells: Vec<i32> = host
                    .core()
                    .with_owned_player_like_cpp(|player| {
                        let now_ms = u64::from(wow_world_core::session::game_time_ms_like_cpp());
                        let mut spells = Vec::new();
                        for btn in start_button..end_button {
                            let Some(record) = player
                                .gameplay_state()
                                .action_buttons
                                .iter()
                                .find(|r| u32::from(r.button) == btn)
                            else {
                                continue;
                            };
                            if record.action_type != ACTION_BUTTON_SPELL_LIKE_CPP
                                || record.action_id == 0
                            {
                                continue;
                            }
                            let sid = record.action_id as i32;
                            let known = player
                                .spell_runtime_like_cpp()
                                .known_spells_like_cpp()
                                .contains(&sid);
                            let category_id = spell_store
                                .and_then(|s| {
                                    s.category_id_at_difficulty(
                                        record.action_id,
                                        map_difficulty_id,
                                        difficulty_store,
                                    )
                                    .ok()
                                })
                                .unwrap_or(0);
                            let on_cd = player.unit().subsystems().spells.history.has_cooldown(
                                record.action_id,
                                category_id,
                                now_ms,
                            );
                            if known && !on_cd {
                                spells.push(sid);
                            }
                        }
                        spells
                    })
                    .unwrap_or_default();

                for sid in candidate_spells {
                    let has_multi_cast = host.core().spell_has_attribute_with_stores_like_cpp(
                        host.hub_ref().catalogs.spell_store().map(AsRef::as_ref),
                        host.hub_ref()
                            .catalogs
                            .difficulty_store()
                            .map(AsRef::as_ref),
                        sid,
                        7,
                        SPELL_ATTR7_CAN_BE_MULTI_CAST_LIKE_CPP,
                    );
                    if !has_multi_cast {
                        continue;
                    }
                    let _ = apply_trigger_spell_effect_like_cpp(
                        host,
                        item_guid_generator,
                        creature_spawn_catalogs,
                        sid,
                        None,
                        caster_guid,
                        caster_guid,
                        cast_id,
                        target_data,
                        metadata,
                    )
                    .await;
                }
            }
            other => {
                if !super::deferred_signals_items_world::consume_batch6_item_world_signal_like_cpp(
                    host,
                    item_guid_generator,
                    creature_spawn_catalogs,
                    caster_guid,
                    player_guid,
                    other,
                )
                .await
                {
                    push_spell_batch6_signal_like_cpp(player_guid, other);
                }
            }
        }
    }

    // 6. Batch 7 signals (`PlayScene`, `PlaySceneScriptPackage`, `JumpCharge`).
    for sig in plan.remaining_batch7 {
        match sig {
            SpellBatch7SignalLikeCpp::PlayScene { scene_id, .. } => {
                let tpl = host
                    .hub_ref()
                    .catalogs
                    .scene_template_store
                    .as_deref()
                    .and_then(|s| s.get_scene_template_like_cpp(scene_id))
                    .copied();
                let pkg_ok = tpl.is_some_and(|t| {
                    host.hub_ref()
                        .catalogs
                        .scene_script_package_store
                        .as_deref()
                        .is_some_and(|pkgs| pkgs.contains(t.scene_package_id))
                });
                if let Some(t) = tpl
                    && pkg_ok
                {
                    play_scene_on_session_like_cpp(
                        host,
                        player_guid,
                        t.scene_id,
                        t.playback_flags,
                        t.scene_package_id,
                        t.encrypted,
                        t.script_id.0,
                    );
                }
            }
            SpellBatch7SignalLikeCpp::PlaySceneScriptPackage { package_id, .. } => {
                let pkg_ok = host
                    .hub_ref()
                    .catalogs
                    .scene_script_package_store
                    .as_deref()
                    .is_some_and(|pkgs| pkgs.contains(package_id));
                if pkg_ok {
                    play_scene_on_session_like_cpp(host, player_guid, 0, 0, package_id, false, 0);
                }
            }
            SpellBatch7SignalLikeCpp::JumpCharge {
                target_guid,
                speed_xy,
                ..
            } => {
                if let Some((start_pos, caster_radius)) =
                    read_unit_pos_and_radius(host, caster_guid)
                    && let Some((target_pos, target_radius)) =
                        read_unit_pos_and_radius(host, target_guid)
                {
                    let dx = target_pos.x - start_pos.x;
                    let dy = target_pos.y - start_pos.y;
                    let dist = (dx * dx + dy * dy).sqrt();
                    let angle = if dist > 0.001 {
                        dy.atan2(dx)
                    } else {
                        start_pos.orientation
                    };
                    let stop_dist = (caster_radius + target_radius + 0.5).min(dist);
                    let travel = (dist - stop_dist).max(0.0);
                    let dest = Position::new(
                        start_pos.x + angle.cos() * travel,
                        start_pos.y + angle.sin() * travel,
                        target_pos.z,
                        angle,
                    );
                    if relocate_unit_on_current_map(host, caster_guid, dest) {
                        let speed = (speed_xy.max(1) as f32).max(20.0);
                        let move_time_ms = ((start_pos.distance(&dest) / speed) * 1000.0)
                            .round()
                            .clamp(100.0, 10_000.0)
                            as u32;
                        let pkt = MonsterMove::single_destination(
                            caster_guid,
                            start_pos,
                            next_jump_charge_spline_id(),
                            move_time_ms,
                            0,
                            dest,
                        );
                        host.send_packet(&pkt);
                        host.broadcast_creature_packet_to_visible_set_like_cpp(
                            caster_guid,
                            pkt.to_bytes(),
                        );
                    }
                }
            }
            other => {
                let handled =
                    super::deferred_signals_scene_object::consume_batch7_scene_object_signal_like_cpp(
                        host,
                        creature_spawn_catalogs,
                        caster_guid,
                        cast_id,
                        target_data,
                        player_guid,
                        &other,
                    )
                    .await
                        || super::deferred_signals_items_world::consume_batch7_item_world_signal_like_cpp(
                            host,
                            item_guid_generator,
                            creature_spawn_catalogs,
                            caster_guid,
                            target_data,
                            metadata,
                            player_guid,
                            other,
                        )
                        .await;
                if !handled {
                    push_spell_batch7_signal_like_cpp(player_guid, other);
                }
            }
        }
    }
}
