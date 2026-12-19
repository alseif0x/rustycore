// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Runtime `CreatureTextMgr` and `CreatureAI::Talk` DTOs, recipient selection,
//! and packet formatting (#27).
//!
//! C++ anchors (`/home/server/woltk-trinity-legacy`):
//! - `Texts/CreatureTextMgr.cpp:173-383` (`SendChat`, `GetRangeForChatType`,
//!   `SendSound`, `SendNonChatPacket`, `SendEmote`)
//! - `Texts/CreatureTextMgrImpl.h:27-166` (`CreatureTextLocalizer`, `SendChatPacket`)
//! - `AI/CreatureAI.cpp:56-59` (`CreatureAI::Talk`)
//! - `AI/SmartScripts/SmartScript.cpp` (`SMART_ACTION_TALK`)

use std::collections::HashMap;

use wow_constants::{ChatMsg, Team};
use wow_core::{ObjectGuid, Position};
use wow_data::{CreatureTextRangeLikeCpp, CreatureTextStoreLikeCpp, SoundKitPlayTypeLikeCpp};
use wow_entities::Creature;
use wow_packet::ServerPacket;
use wow_packet::packets::chat::{ChatMsg as PacketChatMsg, ChatPkt, EmoteMessage};
use wow_packet::packets::misc::{PlayObjectSound, PlaySound};
use wow_world_core::session::directory::{PlayerCreatureTextRecipientLikeCpp, PlayerRegistration};

use crate::creature_text_catalogs::CreatureTextCatalogsLikeCpp;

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

/// Optional overrides for `CreatureTextMgr::SendChat` (`CreatureTextMgr.h:112`).
#[derive(Debug, Clone, Copy)]
pub struct CreatureTextSendOptionsLikeCpp {
    pub whisper_target: Option<ObjectGuid>,
    pub msg_type: ChatMsg,
    pub language: Option<u32>,
    pub range: CreatureTextRangeLikeCpp,
    pub sound: u32,
    pub play_type: SoundKitPlayTypeLikeCpp,
    pub team: Team,
    pub gm_only: bool,
}

impl Default for CreatureTextSendOptionsLikeCpp {
    fn default() -> Self {
        Self {
            whisper_target: None,
            msg_type: ChatMsg::Addon,
            language: None,
            range: CreatureTextRangeLikeCpp::Normal,
            sound: 0,
            play_type: SoundKitPlayTypeLikeCpp::Normal,
            team: Team::Other,
            gm_only: false,
        }
    }
}

/// Snapshot of the speaking creature taken while holding the map guard.
#[derive(Debug, Clone)]
pub struct CreatureTextSpeakerLikeCpp {
    pub guid: ObjectGuid,
    pub entry: u32,
    pub name: String,
    pub gender: u8,
    pub map_id: u16,
    pub instance_id: u32,
    pub zone_id: u32,
    pub area_id: u32,
    pub position: Position,
}

/// One pre-serialized packet ready for lock-free delivery to a registered player.
#[derive(Debug, Clone)]
pub struct CreatureTextDeliveryLikeCpp {
    pub registration: PlayerRegistration,
    pub recipient_guid: ObjectGuid,
    pub packet_bytes: Vec<u8>,
    /// Route to the realm socket (`CONNECTION_TYPE_REALM`, e.g. `SMSG_LFG_PLAYER_REWARD`)
    /// instead of the default instance socket (`CONNECTION_TYPE_INSTANCE`).
    pub realm: bool,
}

/// Outcome of one `CreatureTextMgr::SendChat` invocation.
#[derive(Debug, Clone, Default)]
pub struct CreatureTextSendOutcomeLikeCpp {
    pub duration_ms: u32,
    pub deliveries: Vec<CreatureTextDeliveryLikeCpp>,
}

fn recipient_matches_team_and_gm(
    recipient: &PlayerCreatureTextRecipientLikeCpp,
    team: Team,
    gm_only: bool,
) -> bool {
    if !recipient.is_in_world {
        return false;
    }
    if team != Team::Other && recipient.team != team {
        return false;
    }
    if gm_only && !recipient.is_game_master {
        return false;
    }
    true
}

fn select_recipients_like_cpp<'a>(
    speaker: &CreatureTextSpeakerLikeCpp,
    msg_type: ChatMsg,
    range: CreatureTextRangeLikeCpp,
    whisper_target: Option<ObjectGuid>,
    team: Team,
    gm_only: bool,
    catalogs: &CreatureTextCatalogsLikeCpp,
    all_recipients: &'a [PlayerCreatureTextRecipientLikeCpp],
) -> Vec<&'a PlayerCreatureTextRecipientLikeCpp> {
    // C++ `CreatureTextMgr::SendChatPacket` / `SendNonChatPacket`
    // (`CreatureTextMgr.cpp:294-375`, `CreatureTextMgrImpl.h:76-164`).
    match msg_type {
        ChatMsg::MonsterParty => {
            let Some(target_guid) = whisper_target else {
                return Vec::new();
            };
            let Some(group_guid) = all_recipients
                .iter()
                .find(|r| r.guid == target_guid)
                .and_then(|r| r.group_guid)
            else {
                return Vec::new();
            };
            return all_recipients
                .iter()
                .filter(|r| r.is_in_world && r.group_guid == Some(group_guid))
                .collect();
        }
        ChatMsg::MonsterWhisper | ChatMsg::RaidBossWhisper
            if range == CreatureTextRangeLikeCpp::Normal =>
        {
            let Some(target_guid) = whisper_target else {
                return Vec::new();
            };
            return all_recipients
                .iter()
                .filter(|r| r.is_in_world && r.guid == target_guid)
                .collect();
        }
        _ => {}
    }

    match range {
        CreatureTextRangeLikeCpp::Area => all_recipients
            .iter()
            .filter(|r| {
                r.map_id == speaker.map_id
                    && r.instance_id == speaker.instance_id
                    && r.area_id == speaker.area_id
                    && recipient_matches_team_and_gm(r, team, gm_only)
            })
            .collect(),
        CreatureTextRangeLikeCpp::Zone => all_recipients
            .iter()
            .filter(|r| {
                r.map_id == speaker.map_id
                    && r.instance_id == speaker.instance_id
                    && r.zone_id == speaker.zone_id
                    && recipient_matches_team_and_gm(r, team, gm_only)
            })
            .collect(),
        CreatureTextRangeLikeCpp::Map => all_recipients
            .iter()
            .filter(|r| {
                r.map_id == speaker.map_id
                    && r.instance_id == speaker.instance_id
                    && recipient_matches_team_and_gm(r, team, gm_only)
            })
            .collect(),
        CreatureTextRangeLikeCpp::World => all_recipients
            .iter()
            .filter(|r| recipient_matches_team_and_gm(r, team, gm_only))
            .collect(),
        CreatureTextRangeLikeCpp::Personal => {
            let Some(target_guid) = whisper_target else {
                return Vec::new();
            };
            all_recipients
                .iter()
                .filter(|r| r.is_in_world && r.guid == target_guid)
                .collect()
        }
        CreatureTextRangeLikeCpp::Normal => {
            let dist = CreatureTextStoreLikeCpp::range_for_chat_type_like_cpp(
                msg_type,
                catalogs.listen_range_say,
                catalogs.listen_range_yell,
                catalogs.listen_range_textemote,
            );
            let dist_sq = dist * dist;
            all_recipients
                .iter()
                .filter(|r| {
                    r.map_id == speaker.map_id
                        && r.instance_id == speaker.instance_id
                        && r.position.distance_sq(&speaker.position) <= dist_sq
                        && recipient_matches_team_and_gm(r, team, gm_only)
                })
                .collect()
        }
    }
}

/// C++ `CreatureTextMgr::SendChat` (`CreatureTextMgr.cpp:173-251`).
///
/// Mutates the creature's canonical repeat-group and RNG state, builds sound,
/// emote, and per-locale `ChatPkt` frames in C++ emission order (`SendSound` ->
/// `SendEmote` -> `SendChatPacket`), and returns them for lock-free delivery.
pub fn send_creature_chat_like_cpp(
    creature: &mut Creature,
    speaker: &CreatureTextSpeakerLikeCpp,
    text_group: u8,
    options: CreatureTextSendOptionsLikeCpp,
    catalogs: &CreatureTextCatalogsLikeCpp,
    all_recipients: &[PlayerCreatureTextRecipientLikeCpp],
) -> CreatureTextSendOutcomeLikeCpp {
    let roll = creature.runtime_like_cpp_mut().next_unit_roll_like_cpp();
    let already_said = creature
        .runtime_like_cpp()
        .text_repeat_group_like_cpp(text_group)
        .to_vec();
    let Some((entry, reset_repeats)) = catalogs.texts.select_entry_like_cpp(
        speaker.entry,
        text_group,
        &already_said,
        roll,
    ) else {
        return CreatureTextSendOutcomeLikeCpp::default();
    };
    let entry = entry.clone();

    if reset_repeats {
        creature
            .runtime_like_cpp_mut()
            .clear_text_repeat_group_like_cpp(text_group);
    }

    let final_type = if options.msg_type == ChatMsg::Addon {
        entry.chat_type
    } else {
        options.msg_type
    };
    let final_lang = options.language.unwrap_or(entry.language);
    let (final_sound, final_play_type) = CreatureTextStoreLikeCpp::resolve_sound_like_cpp(
        &entry,
        options.sound,
        options.play_type,
        speaker.gender,
        catalogs.broadcast_texts.as_deref(),
    );
    let final_range = if options.range == CreatureTextRangeLikeCpp::Normal {
        entry.text_range
    } else {
        options.range
    };

    let selected = select_recipients_like_cpp(
        speaker,
        final_type,
        final_range,
        options.whisper_target,
        options.team,
        options.gm_only,
        catalogs,
        all_recipients,
    );

    let mut deliveries = Vec::new();

    // 1. SendSound (C++ `CreatureTextMgr.cpp:228-229, 272-290`).
    if final_sound != 0 {
        let sound_bytes = match final_play_type {
            SoundKitPlayTypeLikeCpp::ObjectSound => options
                .whisper_target
                .and_then(|target_guid| {
                    all_recipients
                        .iter()
                        .find(|r| r.guid == target_guid)
                        .map(|target| {
                            PlayObjectSound {
                                sound_kit_id: final_sound as i32,
                                source_object_guid: speaker.guid,
                                target_object_guid: target.guid,
                                position: target.position,
                                broadcast_text_id: entry.broadcast_text_id as i32,
                            }
                            .to_bytes()
                        })
                })
                .unwrap_or_else(|| {
                    PlaySound {
                        sound_kit_id: final_sound as i32,
                        source_object_guid: speaker.guid,
                        broadcast_text_id: entry.broadcast_text_id as i32,
                    }
                    .to_bytes()
                }),
            SoundKitPlayTypeLikeCpp::Normal => PlaySound {
                sound_kit_id: final_sound as i32,
                source_object_guid: speaker.guid,
                broadcast_text_id: entry.broadcast_text_id as i32,
            }
            .to_bytes(),
        };
        for recipient in &selected {
            deliveries.push(CreatureTextDeliveryLikeCpp {
                registration: recipient.registration,
                recipient_guid: recipient.guid,
                packet_bytes: sound_bytes.clone(),
                realm: false,
            });
        }
    }

    // 2. SendEmote (C++ `CreatureTextMgr.cpp:235-236, 377-383`).
    if entry.emote != 0 {
        let emote_bytes = EmoteMessage {
            guid: speaker.guid,
            emote_id: entry.emote as i32,
            spell_visual_kit_ids: Vec::new(),
            sequence_variation: 0,
        }
        .to_bytes();
        // C++ `Unit::HandleEmoteCommand` sends SMSG_EMOTE to nearby observers.
        let emote_dist_sq = catalogs.listen_range_yell.max(60.0).powi(2);
        for recipient in all_recipients {
            if recipient.is_in_world
                && recipient.map_id == speaker.map_id
                && recipient.instance_id == speaker.instance_id
                && recipient.position.distance_sq(&speaker.position) <= emote_dist_sq
            {
                deliveries.push(CreatureTextDeliveryLikeCpp {
                    registration: recipient.registration,
                    recipient_guid: recipient.guid,
                    packet_bytes: emote_bytes.clone(),
                    realm: false,
                });
            }
        }
    }

    // 3. SendChatPacket with per-locale caching (C++ `CreatureTextLocalizer`).
    let is_whisper = matches!(
        final_type,
        ChatMsg::MonsterWhisper | ChatMsg::RaidBossWhisper
    );
    let mut locale_text_cache: HashMap<&str, String> = HashMap::new();
    let mut shared_packet_cache: HashMap<&str, Vec<u8>> = HashMap::new();

    for recipient in &selected {
        let locale_key = if recipient.locale.is_empty() {
            "enUS"
        } else {
            recipient.locale.as_str()
        };
        let packet_bytes = if is_whisper {
            let text = locale_text_cache
                .entry(locale_key)
                .or_insert_with(|| {
                    catalogs.texts.localized_text_with_locales_like_cpp(
                        &entry,
                        speaker.gender,
                        locale_key,
                        catalogs.broadcast_texts.as_deref(),
                        catalogs.broadcast_text_locales.as_deref(),
                    )
                })
                .clone();
            ChatPkt {
                msg_type: to_packet_chat_msg_like_cpp(final_type),
                language: final_lang,
                sender_guid: speaker.guid,
                sender_name: speaker.name.clone(),
                target_guid: recipient.guid,
                target_name: recipient.name.clone(),
                prefix: String::new(),
                channel: String::new(),
                text,
                virtual_realm: catalogs.virtual_realm,
            }
            .to_bytes()
        } else {
            shared_packet_cache
                .entry(locale_key)
                .or_insert_with(|| {
                    let text = locale_text_cache
                        .entry(locale_key)
                        .or_insert_with(|| {
                            catalogs.texts.localized_text_with_locales_like_cpp(
                                &entry,
                                speaker.gender,
                                locale_key,
                                catalogs.broadcast_texts.as_deref(),
                                catalogs.broadcast_text_locales.as_deref(),
                            )
                        })
                        .clone();
                    let (target_guid, target_name) = options
                        .whisper_target
                        .and_then(|guid| {
                            all_recipients
                                .iter()
                                .find(|r| r.guid == guid)
                                .map(|r| (r.guid, r.name.clone()))
                        })
                        .unwrap_or((ObjectGuid::EMPTY, String::new()));
                    ChatPkt {
                        msg_type: to_packet_chat_msg_like_cpp(final_type),
                        language: final_lang,
                        sender_guid: speaker.guid,
                        sender_name: speaker.name.clone(),
                        target_guid,
                        target_name,
                        prefix: String::new(),
                        channel: String::new(),
                        text,
                        virtual_realm: catalogs.virtual_realm,
                    }
                    .to_bytes()
                })
                .clone()
        };
        deliveries.push(CreatureTextDeliveryLikeCpp {
            registration: recipient.registration,
            recipient_guid: recipient.guid,
            packet_bytes,
            realm: false,
        });
    }

    creature
        .runtime_like_cpp_mut()
        .set_text_repeat_id_like_cpp(text_group, entry.id);

    CreatureTextSendOutcomeLikeCpp {
        duration_ms: entry.duration,
        deliveries,
    }
}

/// C++ `CreatureAI::Talk` (`AI/CreatureAI.cpp:56-59`).
pub fn creature_ai_talk_like_cpp(
    creature: &mut Creature,
    speaker: &CreatureTextSpeakerLikeCpp,
    text_group: u8,
    whisper_target: Option<ObjectGuid>,
    catalogs: &CreatureTextCatalogsLikeCpp,
    all_recipients: &[PlayerCreatureTextRecipientLikeCpp],
) -> CreatureTextSendOutcomeLikeCpp {
    send_creature_chat_like_cpp(
        creature,
        speaker,
        text_group,
        CreatureTextSendOptionsLikeCpp {
            whisper_target,
            ..CreatureTextSendOptionsLikeCpp::default()
        },
        catalogs,
        all_recipients,
    )
}
