// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Runtime `CreatureTextMgr`, `CreatureAI::Talk`, and SmartAI `SMART_ACTION_TALK`
//! lifecycle hooks (#27).
//!
//! C++ anchors (`/home/server/woltk-trinity-legacy`):
//! - `Texts/CreatureTextMgr.cpp:173-383` (`SendChat`, `GetRangeForChatType`,
//!   `SendSound`, `SendNonChatPacket`, `SendEmote`)
//! - `Texts/CreatureTextMgrImpl.h:27-166` (`CreatureTextLocalizer`, `SendChatPacket`)
//! - `AI/CreatureAI.cpp:56-59` (`CreatureAI::Talk`)
//! - `AI/SmartScripts/SmartScript.cpp` (`SMART_ACTION_TALK`)

use std::collections::HashMap;
use std::sync::Arc;

use wow_constants::{ChatMsg, Team};
use wow_core::{ObjectGuid, Position};
use wow_data::{
    BroadcastTextStore, CreatureTextRangeLikeCpp, CreatureTextStoreLikeCpp,
    DEFAULT_LISTEN_RANGE_SAY_LIKE_CPP, DEFAULT_LISTEN_RANGE_TEXTEMOTE_LIKE_CPP,
    DEFAULT_LISTEN_RANGE_YELL_LIKE_CPP, SmartTalkCatalogLikeCpp, SmartTalkTriggerKindLikeCpp,
    SoundKitPlayTypeLikeCpp,
};
use wow_entities::Creature;
use wow_packet::ServerPacket;
use wow_packet::packets::chat::{ChatMsg as PacketChatMsg, ChatPkt, EmoteMessage};
use wow_packet::packets::misc::{PlayObjectSound, PlaySound};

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
use wow_world_core::session::SharedCanonicalMapManager;
use wow_world_core::session::directory::{
    PlayerCreatureTextRecipientLikeCpp, PlayerRegistration, PlayerRegistry,
};

/// Immutable creature-text and SmartAI catalogs shared across ticks.
/// Optional post-lifecycle delivery hook invoked after SmartAI / legacy lifecycle talks.
/// Receives a lazy recipient snapshot callback (so callers with no pending talks avoid scanning
/// `PlayerRegistry`) and returns pre-serialized packets for lock-free delivery.
pub type PostLifecycleTalksHookLikeCpp = Arc<
    dyn Fn(
            &CreatureTextCatalogsLikeCpp,
            &SharedCanonicalMapManager,
            &dyn Fn() -> Vec<PlayerCreatureTextRecipientLikeCpp>,
            Option<&HashMap<u32, String>>,
            u32,
            Option<&crate::smart_script_runtime::SmartScriptTickSummaryLikeCpp>,
            &mut Vec<(u16, u32)>,
        ) -> Vec<CreatureTextDeliveryLikeCpp>
        + Send
        + Sync,
>;

/// Callback executed after dropping `smart_runtime_state` (holding `MapManager` before
/// `CanonicalSpawnMetadataLikeCpp`, matching `update_loop.rs`) for `SMART_ACTION_SPAWN_SPAWNGROUP`
/// (`131`) and `SMART_ACTION_DESPAWN_SPAWNGROUP` (`132`).
/// Args: `(map, group_id, spawn, spawn_flags)`. Returns `true` if live spawns or active state changed.
pub type SmartSpawnGroupHookLikeCpp =
    Arc<dyn Fn(&mut wow_map::Map, u32, bool, u32) -> bool + Send + Sync>;

/// Shared read-only `CreatureTemplate` / stats / model-info catalogs used by
/// `summon_temporary_creature_like_cpp` (`L15` / `#48`).
#[derive(Clone)]
pub struct CreatureSummonTemplateCatalogsLikeCpp {
    pub template_store: Arc<wow_data::CreatureTemplateLifecycleStoreLikeCpp>,
    pub difficulty_store: Arc<wow_data::CreatureDifficultyStoreLikeCpp>,
    pub base_stats_store: Arc<wow_data::CreatureBaseStatsStoreLikeCpp>,
    pub health_rates: wow_data::CreatureClassificationHealthRatesLikeCpp,
    pub model_info_store: Arc<wow_data::CreatureModelInfoStoreLikeCpp>,
}

#[derive(Clone)]
pub struct CreatureTextCatalogsLikeCpp {
    pub texts: Arc<CreatureTextStoreLikeCpp>,
    pub smart_talks: Arc<SmartTalkCatalogLikeCpp>,
    pub smart_scripts: Arc<wow_ai::SmartScriptStore>,
    pub smart_runtime_state:
        Arc<std::sync::Mutex<crate::smart_script_runtime::CreatureSmartScriptRuntimeStateLikeCpp>>,
    pub broadcast_texts: Option<Arc<BroadcastTextStore>>,
    pub spell_store: Option<Arc<wow_data::SpellStore>>,
    pub equipment_store: Option<Arc<wow_data::CreatureEquipmentStoreLikeCpp>>,
    pub criteria_tree_catalog: Option<Arc<wow_world_core::session::CriteriaTreeCatalogLikeCpp>>,
    pub phase_store: Option<Arc<wow_data::PhaseStore>>,
    pub phase_group_store: Option<Arc<wow_data::PhaseGroupStore>>,
    pub waypoint_paths: Option<Arc<std::collections::BTreeMap<u32, wow_movement::WaypointPath>>>,
    pub summon_templates: Option<CreatureSummonTemplateCatalogsLikeCpp>,
    pub spawn_group_hook: Option<SmartSpawnGroupHookLikeCpp>,
    pub post_lifecycle_hook: Option<PostLifecycleTalksHookLikeCpp>,
    pub listen_range_say: f32,
    pub listen_range_yell: f32,
    pub listen_range_textemote: f32,
    pub virtual_realm: u32,
}

impl Default for CreatureTextCatalogsLikeCpp {
    fn default() -> Self {
        Self {
            texts: Arc::new(CreatureTextStoreLikeCpp::default()),
            smart_talks: Arc::new(SmartTalkCatalogLikeCpp::default()),
            smart_scripts: Arc::new(wow_ai::SmartScriptStore::default()),
            smart_runtime_state: Arc::new(std::sync::Mutex::new(
                crate::smart_script_runtime::CreatureSmartScriptRuntimeStateLikeCpp::default(),
            )),
            broadcast_texts: None,
            spell_store: None,
            equipment_store: None,
            criteria_tree_catalog: None,
            phase_store: None,
            phase_group_store: None,
            waypoint_paths: None,
            summon_templates: None,
            spawn_group_hook: None,
            post_lifecycle_hook: None,
            listen_range_say: DEFAULT_LISTEN_RANGE_SAY_LIKE_CPP,
            listen_range_yell: DEFAULT_LISTEN_RANGE_YELL_LIKE_CPP,
            listen_range_textemote: DEFAULT_LISTEN_RANGE_TEXTEMOTE_LIKE_CPP,
            virtual_realm: 0,
        }
    }
}

impl CreatureTextCatalogsLikeCpp {
    #[must_use]
    pub fn from_loaded_parts_like_cpp(
        texts: Arc<CreatureTextStoreLikeCpp>,
        smart_talks: Arc<SmartTalkCatalogLikeCpp>,
        broadcast_texts: Option<Arc<BroadcastTextStore>>,
        listen_range_say: f32,
        listen_range_yell: f32,
        listen_range_textemote: f32,
        virtual_realm: u32,
    ) -> Self {
        Self {
            texts,
            smart_talks,
            smart_scripts: Arc::new(wow_ai::SmartScriptStore::default()),
            smart_runtime_state: Arc::new(std::sync::Mutex::new(
                crate::smart_script_runtime::CreatureSmartScriptRuntimeStateLikeCpp::default(),
            )),
            broadcast_texts,
            spell_store: None,
            equipment_store: None,
            criteria_tree_catalog: None,
            phase_store: None,
            phase_group_store: None,
            waypoint_paths: None,
            summon_templates: None,
            spawn_group_hook: None,
            post_lifecycle_hook: None,
            listen_range_say,
            listen_range_yell,
            listen_range_textemote,
            virtual_realm,
        }
    }

    #[must_use]
    pub fn with_smart_scripts_like_cpp(mut self, smart_scripts: Arc<wow_ai::SmartScriptStore>) -> Self {
        self.smart_scripts = smart_scripts;
        self
    }

    #[must_use]
    pub fn with_texts_like_cpp(mut self, texts: Arc<CreatureTextStoreLikeCpp>) -> Self {
        self.texts = texts;
        self
    }

    #[must_use]
    pub fn with_spell_store_like_cpp(mut self, spell_store: Arc<wow_data::SpellStore>) -> Self {
        self.spell_store = Some(spell_store);
        self
    }

    #[must_use]
    pub fn with_equipment_store_like_cpp(
        mut self,
        equipment_store: Arc<wow_data::CreatureEquipmentStoreLikeCpp>,
    ) -> Self {
        self.equipment_store = Some(equipment_store);
        self
    }

    #[must_use]
    pub fn with_criteria_tree_catalog_like_cpp(
        mut self,
        catalog: Option<Arc<wow_world_core::session::CriteriaTreeCatalogLikeCpp>>,
    ) -> Self {
        self.criteria_tree_catalog = catalog;
        self
    }

    #[must_use]
    pub fn with_phase_stores_like_cpp(
        mut self,
        phase_store: Arc<wow_data::PhaseStore>,
        phase_group_store: Arc<wow_data::PhaseGroupStore>,
    ) -> Self {
        self.phase_store = Some(phase_store);
        self.phase_group_store = Some(phase_group_store);
        self
    }

    #[must_use]
    pub fn with_waypoint_paths_like_cpp(
        mut self,
        waypoint_paths: Arc<std::collections::BTreeMap<u32, wow_movement::WaypointPath>>,
    ) -> Self {
        self.waypoint_paths = Some(waypoint_paths);
        self
    }

    #[must_use]
    pub fn with_summon_template_catalogs_like_cpp(
        mut self,
        template_store: Arc<wow_data::CreatureTemplateLifecycleStoreLikeCpp>,
        difficulty_store: Arc<wow_data::CreatureDifficultyStoreLikeCpp>,
        base_stats_store: Arc<wow_data::CreatureBaseStatsStoreLikeCpp>,
        health_rates: wow_data::CreatureClassificationHealthRatesLikeCpp,
        model_info_store: Arc<wow_data::CreatureModelInfoStoreLikeCpp>,
    ) -> Self {
        self.summon_templates = Some(CreatureSummonTemplateCatalogsLikeCpp {
            template_store,
            difficulty_store,
            base_stats_store,
            health_rates,
            model_info_store,
        });
        self
    }

    #[must_use]
    pub fn with_post_lifecycle_hook_like_cpp(mut self, hook: PostLifecycleTalksHookLikeCpp) -> Self {
        self.post_lifecycle_hook = Some(hook);
        self
    }

    #[must_use]
    pub fn with_spawn_group_hook_like_cpp(mut self, hook: SmartSpawnGroupHookLikeCpp) -> Self {
        self.spawn_group_hook = Some(hook);
        self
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
                    catalogs.texts.localized_text_like_cpp(
                        &entry,
                        speaker.gender,
                        locale_key,
                        catalogs.broadcast_texts.as_deref(),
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
                            catalogs.texts.localized_text_like_cpp(
                                &entry,
                                speaker.gender,
                                locale_key,
                                catalogs.broadcast_texts.as_deref(),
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

fn trigger_index_like_cpp(trigger: SmartTalkTriggerKindLikeCpp) -> usize {
    match trigger {
        SmartTalkTriggerKindLikeCpp::Spawn => 0,
        SmartTalkTriggerKindLikeCpp::Aggro => 1,
        SmartTalkTriggerKindLikeCpp::Evade => 2,
        SmartTalkTriggerKindLikeCpp::Death => 3,
    }
}

/// Fire any `smart_scripts` `SMART_ACTION_TALK` bindings for a creature
/// lifecycle event (`Spawn`, `Aggro`, `Evade`, `Death`), enforcing the
/// canonical one-shot latch so repeated evade/reset ticks never speak twice.
pub fn trigger_creature_smart_talk_like_cpp(
    creature: &mut Creature,
    speaker: &CreatureTextSpeakerLikeCpp,
    trigger: SmartTalkTriggerKindLikeCpp,
    invoker_guid: Option<ObjectGuid>,
    catalogs: &CreatureTextCatalogsLikeCpp,
    all_recipients: &[PlayerCreatureTextRecipientLikeCpp],
) -> Vec<CreatureTextDeliveryLikeCpp> {
    let spawn_id = (creature.spawn_id() != 0).then_some(creature.spawn_id());
    let bindings = catalogs.smart_talks.bindings_for_creature_like_cpp(
        speaker.entry,
        spawn_id,
        trigger,
    );
    if bindings.is_empty() {
        return Vec::new();
    }
    if !creature
        .runtime_like_cpp_mut()
        .try_claim_talk_lifecycle_trigger_like_cpp(trigger_index_like_cpp(trigger))
    {
        return Vec::new();
    }

    let mut deliveries = Vec::new();
    for binding in bindings {
        if binding.event_chance < 100 {
            let roll = creature.runtime_like_cpp_mut().next_unit_roll_like_cpp() * 100.0;
            if roll >= f64::from(binding.event_chance) {
                continue;
            }
        }
        let whisper_target = if binding.use_talk_target {
            invoker_guid
        } else {
            invoker_guid
        };
        let outcome = creature_ai_talk_like_cpp(
            creature,
            speaker,
            binding.text_group,
            whisper_target,
            catalogs,
            all_recipients,
        );
        deliveries.extend(outcome.deliveries);
    }
    deliveries
}

/// One creature lifecycle transition eligible for `SMART_ACTION_TALK`.
#[derive(Debug, Clone, Copy)]
pub struct CreatureLifecycleTalkEventLikeCpp {
    pub map_id: u16,
    pub instance_id: u32,
    pub creature_guid: ObjectGuid,
    pub trigger: SmartTalkTriggerKindLikeCpp,
    pub invoker_guid: Option<ObjectGuid>,
}

/// Resolve and deliver creature lifecycle talks outside map locks:
/// 1. Snapshot connected recipients from `PlayerRegistry`.
/// 2. Under a brief `MapManager` lock, resolve each creature, claim its
///    lifecycle latch, select text/emote/sound, and serialize packets.
/// 3. Release `MapManager` and deliver packets through `PlayerRegistry`.
pub fn dispatch_canonical_creature_lifecycle_talks_like_cpp(
    events: &[CreatureLifecycleTalkEventLikeCpp],
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: impl Fn(ObjectGuid) -> Option<ObjectGuid>,
    creature_names: Option<&HashMap<u32, String>>,
) -> usize {
    if events.is_empty() || catalogs.texts.is_empty() || catalogs.smart_talks.is_empty() {
        return 0;
    }

    let recipients = registry.creature_text_recipients(group_for_player);
    if recipients.is_empty() {
        return 0;
    }

    let deliveries = {
        let Ok(mut guard) = manager.lock() else {
            return 0;
        };
        let mut out = Vec::new();
        for event in events {
            let Some(map) = guard.find_map_mut(u32::from(event.map_id), event.instance_id) else {
                continue;
            };
            let _ = map
                .map_mut()
                .with_creature_mut_like_cpp(event.creature_guid, |creature| {
                    let entry = creature.entry();
                    let name = creature_names
                        .and_then(|names| names.get(&entry))
                        .cloned()
                        .unwrap_or_else(|| format!("Creature {entry}"));
                    let speaker = CreatureTextSpeakerLikeCpp {
                        guid: event.creature_guid,
                        entry,
                        name,
                        gender: creature.unit().data().sex,
                        map_id: event.map_id,
                        instance_id: event.instance_id,
                        zone_id: 0,
                        area_id: 0,
                        position: creature.position(),
                    };
                    out.extend(trigger_creature_smart_talk_like_cpp(
                        creature,
                        &speaker,
                        event.trigger,
                        event.invoker_guid,
                        catalogs,
                        &recipients,
                    ));
                });
        }
        out
    };

    deliver_creature_text_packets_like_cpp(&deliveries, registry)
}

/// Deliver pre-serialized `CreatureTextMgr` packets to registered players.
pub fn deliver_creature_text_packets_like_cpp(
    deliveries: &[CreatureTextDeliveryLikeCpp],
    registry: &PlayerRegistry,
) -> usize {
    let mut delivered = 0usize;
    for delivery in deliveries {
        if registry
            .try_send_current_packet(delivery.registration, delivery.packet_bytes.clone())
            .is_ok()
        {
            delivered += 1;
        }
    }
    delivered
}

/// Extract spawn, aggro, evade, and death talk events from one admitted
/// creature phase tick outcome and deliver them outside all map locks (#27).
pub fn deliver_admitted_creature_lifecycle_talks_like_cpp(
    phases: &crate::AdmittedCreatureCombatPhasesOutcomeLikeCpp,
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: impl Fn(ObjectGuid) -> Option<ObjectGuid>,
    creature_names: Option<&HashMap<u32, String>>,
) -> usize {
    let (delivered, smart_summary) = if !catalogs.smart_scripts.is_empty() {
        let smart_summary = crate::smart_script_runtime::run_admitted_creature_smart_scripts_like_cpp(
            phases,
            catalogs,
            manager,
            registry,
            &group_for_player,
            creature_names,
        );
        (smart_summary.packets_delivered, Some(smart_summary))
    } else if catalogs.texts.is_empty() || catalogs.smart_talks.is_empty() {
        (0, None)
    } else {
        let mut events = Vec::new();
        for &(map_id, instance_id, creature_guid) in &phases.lifecycle.spawned_guids_like_cpp {
            events.push(CreatureLifecycleTalkEventLikeCpp {
                map_id,
                instance_id,
                creature_guid,
                trigger: SmartTalkTriggerKindLikeCpp::Spawn,
                invoker_guid: None,
            });
        }
        for cmd in &phases.aggro_committed_starts {
            events.push(CreatureLifecycleTalkEventLikeCpp {
                map_id: cmd.map_id,
                instance_id: cmd.instance_id,
                creature_guid: cmd.attacker_guid,
                trigger: SmartTalkTriggerKindLikeCpp::Aggro,
                invoker_guid: Some(cmd.victim_guid),
            });
        }
        for cmd in &phases.aggro_committed_stops {
            events.push(CreatureLifecycleTalkEventLikeCpp {
                map_id: cmd.map_id,
                instance_id: cmd.instance_id,
                creature_guid: cmd.attacker_guid,
                trigger: SmartTalkTriggerKindLikeCpp::Evade,
                invoker_guid: Some(cmd.victim_guid),
            });
        }
        for cmd in &phases.player_melee.commands {
            if let Some(kill) = &cmd.killed_creature {
                events.push(CreatureLifecycleTalkEventLikeCpp {
                    map_id: cmd.map_id,
                    instance_id: cmd.instance_id,
                    creature_guid: kill.creature_guid,
                    trigger: SmartTalkTriggerKindLikeCpp::Death,
                    invoker_guid: Some(cmd.attacker_guid),
                });
            }
        }
        for &(map_id, instance_id, creature_guid) in &phases.lifecycle.died_guids_like_cpp {
            events.push(CreatureLifecycleTalkEventLikeCpp {
                map_id,
                instance_id,
                creature_guid,
                trigger: SmartTalkTriggerKindLikeCpp::Death,
                invoker_guid: None,
            });
        }
        let count = dispatch_canonical_creature_lifecycle_talks_like_cpp(
            &events,
            catalogs,
            manager,
            registry,
            &group_for_player,
            creature_names,
        );
        (count, None)
    };
    if let Some(hook) = catalogs.post_lifecycle_hook.as_ref() {
        let cached: std::cell::OnceCell<Vec<PlayerCreatureTextRecipientLikeCpp>> =
            std::cell::OnceCell::new();
        let snapshot_recipients = || {
            cached
                .get_or_init(|| registry.creature_text_recipients(&group_for_player))
                .clone()
        };
        let mut dirty_maps = Vec::new();
        let extra = hook(
            catalogs,
            manager,
            &snapshot_recipients,
            creature_names,
            phases.admitted_diff_ms,
            smart_summary.as_ref(),
            &mut dirty_maps,
        );
        if !dirty_maps.is_empty() {
            let recipients = cached.get_or_init(|| registry.creature_text_recipients(&group_for_player));
            for &(map_id, instance_id) in &dirty_maps {
                for r in recipients {
                    if r.is_in_world && r.map_id == map_id && r.instance_id == instance_id {
                        let _ = registry.request_current_visibility_refresh(
                            r.registration,
                            map_id,
                            instance_id,
                        );
                    }
                }
            }
        }
        if !extra.is_empty() {
            return delivered + deliver_creature_text_packets_like_cpp(&extra, registry);
        }
    }
    delivered
}
