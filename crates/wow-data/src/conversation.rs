// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ `ConversationDataStore` (`Globals/ConversationDataStore.{h,cpp}`) and
//! `ConversationLine.db2` (`DB2Structure.h:894-905`, layout hash `0x9EE67C1B`).

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result};
use tracing::{info, warn};

use crate::wdc4::Wdc4Reader;

/// C++ `ConversationFlags::AllowWithoutSpawnedActor` (`ConversationDataStore.h:76`).
pub const CONVERSATION_FLAG_ALLOW_WITHOUT_SPAWNED_ACTOR_LIKE_CPP: u8 = 0x04;

/// Decoded `ConversationLine.db2` row (`DB2Structure.h:894-905`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ConversationLineEntryLikeCpp {
    pub id: u32,
    pub broadcast_text_id: u32,
    pub spell_visual_kit_id: u32,
    pub additional_duration_ms: i32,
    pub next_conversation_line_id: u16,
    pub anim_kit_id: u16,
    pub speech_type: u8,
    pub start_animation: u8,
    pub end_animation: u8,
}

/// Decoded row from `world.conversation_line_template`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ConversationLineTemplateLikeCpp {
    pub id: u32,
    pub ui_camera_id: u32,
    pub actor_idx: u8,
    pub flags: u8,
    pub chat_type: u8,
}

/// Raw decoded row from `world.conversation_actors`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ConversationActorRowLikeCpp {
    pub conversation_id: u32,
    pub conversation_actor_id: u32,
    pub conversation_actor_guid: u64,
    pub idx: u16,
    pub creature_id: u32,
    pub creature_display_info_id: u32,
    pub no_actor_object: u8,
    pub active_player_object: u8,
}

/// Validated actor payload (`ConversationDataStore.h:29-58`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConversationActorDataLikeCpp {
    WorldObject {
        spawn_id: u64,
    },
    NoObject {
        creature_id: u32,
        creature_display_info_id: u32,
    },
    ActivePlayer,
    TalkingHead {
        creature_id: u32,
        creature_display_info_id: u32,
    },
}

/// Validated actor entry attached to a [`ConversationTemplateLikeCpp`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConversationActorTemplateLikeCpp {
    pub id: i32,
    pub index: u32,
    pub data: ConversationActorDataLikeCpp,
}

/// Raw decoded row from `world.conversation_template`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConversationTemplateRowLikeCpp {
    pub id: u32,
    pub first_line_id: u32,
    pub texture_kit_id: u32,
    pub flags: u8,
    pub script_name: String,
}

/// Validated conversation template (`ConversationDataStore.h`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConversationTemplateLikeCpp {
    pub id: u32,
    pub first_line_id: u32,
    pub texture_kit_id: u32,
    pub flags: u8,
    pub script_name: String,
    pub actors: Vec<ConversationActorTemplateLikeCpp>,
    pub lines: Vec<ConversationLineTemplateLikeCpp>,
}

/// Read-only `ConversationLine.db2` + `conversation_*` SQL store.
#[derive(Debug, Default, Clone)]
pub struct ConversationDataStoreLikeCpp {
    db2_lines: HashMap<u32, ConversationLineEntryLikeCpp>,
    line_templates: HashMap<u32, ConversationLineTemplateLikeCpp>,
    templates: HashMap<u32, ConversationTemplateLikeCpp>,
}

/// Load `ConversationLine.db2` from `<data_dir>/dbc/<locale>/ConversationLine.db2`.
pub fn load_conversation_lines_db2_like_cpp(
    data_dir: &str,
    locale: &str,
) -> Result<Vec<ConversationLineEntryLikeCpp>> {
    let path = Path::new(data_dir)
        .join("dbc")
        .join(locale)
        .join("ConversationLine.db2");
    let reader =
        Wdc4Reader::open(&path).with_context(|| format!("failed to open {}", path.display()))?;
    let mut rows = Vec::with_capacity(reader.total_count());
    for (id, idx) in reader.iter_records() {
        rows.push(ConversationLineEntryLikeCpp {
            id,
            broadcast_text_id: reader.get_field_u32(idx, 0),
            spell_visual_kit_id: reader.get_field_u32(idx, 1),
            additional_duration_ms: reader.get_field_i32(idx, 2),
            next_conversation_line_id: reader.get_field_u16(idx, 3),
            anim_kit_id: reader.get_field_u16(idx, 4),
            speech_type: reader.get_field_u8(idx, 5),
            start_animation: reader.get_field_u8(idx, 6),
            end_animation: reader.get_field_u8(idx, 7),
        });
    }
    info!("Loaded {} rows from {}", rows.len(), path.display());
    Ok(rows)
}

impl ConversationDataStoreLikeCpp {
    /// Build from DB2 lines and SQL rows matching `ConversationDataStore::LoadConversationTemplates`
    /// (`ConversationDataStore.cpp:35-268`), including backward correction of `FirstLineId` with
    /// cycle guards on malformed data.
    #[must_use]
    pub fn from_sources_like_cpp(
        db2_line_rows: impl IntoIterator<Item = ConversationLineEntryLikeCpp>,
        line_template_rows: impl IntoIterator<Item = ConversationLineTemplateLikeCpp>,
        actor_rows: impl IntoIterator<Item = ConversationActorRowLikeCpp>,
        template_rows: impl IntoIterator<Item = ConversationTemplateRowLikeCpp>,
        has_creature_template: impl Fn(u32) -> bool,
        has_creature_spawn: impl Fn(u64) -> bool,
        has_display_info: impl Fn(u32) -> bool,
    ) -> Self {
        let mut db2_lines = HashMap::new();
        for row in db2_line_rows {
            db2_lines.insert(row.id, row);
        }

        let mut line_templates = HashMap::new();
        for row in line_template_rows {
            if !db2_lines.contains_key(&row.id) {
                continue;
            }
            line_templates.insert(row.id, row);
        }

        let mut actors_by_conversation: HashMap<u32, Vec<ConversationActorTemplateLikeCpp>> =
            HashMap::new();
        for row in actor_rows {
            let data = if row.active_player_object == 1 {
                ConversationActorDataLikeCpp::ActivePlayer
            } else if row.no_actor_object == 1 {
                if !has_creature_template(row.creature_id)
                    || (row.creature_display_info_id != 0
                        && !has_display_info(row.creature_display_info_id))
                {
                    continue;
                }
                ConversationActorDataLikeCpp::NoObject {
                    creature_id: row.creature_id,
                    creature_display_info_id: row.creature_display_info_id,
                }
            } else if row.conversation_actor_guid != 0 || row.creature_id == 0 {
                if !has_creature_spawn(row.conversation_actor_guid) {
                    continue;
                }
                ConversationActorDataLikeCpp::WorldObject {
                    spawn_id: row.conversation_actor_guid,
                }
            } else {
                if !has_creature_template(row.creature_id)
                    || (row.creature_display_info_id != 0
                        && !has_display_info(row.creature_display_info_id))
                {
                    continue;
                }
                ConversationActorDataLikeCpp::TalkingHead {
                    creature_id: row.creature_id,
                    creature_display_info_id: row.creature_display_info_id,
                }
            };
            actors_by_conversation
                .entry(row.conversation_id)
                .or_default()
                .push(ConversationActorTemplateLikeCpp {
                    id: row.conversation_actor_id as i32,
                    index: u32::from(row.idx),
                    data,
                });
        }

        let mut prev_line_ids: HashMap<u32, u32> = HashMap::new();
        for line in db2_lines.values() {
            if line.next_conversation_line_id != 0 {
                prev_line_ids.insert(u32::from(line.next_conversation_line_id), line.id);
            }
        }

        let mut templates = HashMap::new();
        for row in template_rows {
            let mut first_line_id = row.first_line_id;
            let mut back_seen = HashSet::new();
            while back_seen.insert(first_line_id)
                && let Some(&prev) = prev_line_ids.get(&first_line_id)
            {
                first_line_id = prev;
            }
            if first_line_id != row.first_line_id {
                warn!(
                    conversation_id = row.id,
                    configured = row.first_line_id,
                    corrected = first_line_id,
                    "conversation_template FirstLineId corrected backward"
                );
            }
            let mut lines = Vec::new();
            let mut fwd_seen = HashSet::new();
            let mut cursor = db2_lines.get(&first_line_id);
            while let Some(entry) = cursor {
                if !fwd_seen.insert(entry.id) {
                    break;
                }
                if let Some(&tpl) = line_templates.get(&entry.id) {
                    lines.push(tpl);
                }
                if entry.next_conversation_line_id == 0 {
                    break;
                }
                cursor = db2_lines.get(&u32::from(entry.next_conversation_line_id));
            }
            let actors = actors_by_conversation.remove(&row.id).unwrap_or_default();
            templates.insert(
                row.id,
                ConversationTemplateLikeCpp {
                    id: row.id,
                    first_line_id,
                    texture_kit_id: row.texture_kit_id,
                    flags: row.flags,
                    script_name: row.script_name,
                    actors,
                    lines,
                },
            );
        }

        Self {
            db2_lines,
            line_templates,
            templates,
        }
    }

    #[must_use]
    pub fn get_template(&self, id: u32) -> Option<&ConversationTemplateLikeCpp> {
        self.templates.get(&id)
    }

    #[must_use]
    pub fn get_db2_line(&self, id: u32) -> Option<&ConversationLineEntryLikeCpp> {
        self.db2_lines.get(&id)
    }

    #[must_use]
    pub fn get_line_template(&self, id: u32) -> Option<&ConversationLineTemplateLikeCpp> {
        self.line_templates.get(&id)
    }

    #[must_use]
    pub fn template_count(&self) -> usize {
        self.templates.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversation_store_corrects_first_line_and_guards_cycles_and_actors() {
        let store = ConversationDataStoreLikeCpp::from_sources_like_cpp(
            [
                ConversationLineEntryLikeCpp {
                    id: 10,
                    additional_duration_ms: 1_500,
                    next_conversation_line_id: 11,
                    ..Default::default()
                },
                ConversationLineEntryLikeCpp {
                    id: 11,
                    additional_duration_ms: 2_000,
                    next_conversation_line_id: 0,
                    ..Default::default()
                },
                ConversationLineEntryLikeCpp {
                    id: 20,
                    next_conversation_line_id: 21,
                    ..Default::default()
                },
                ConversationLineEntryLikeCpp {
                    id: 21,
                    next_conversation_line_id: 20,
                    ..Default::default()
                },
            ],
            [
                ConversationLineTemplateLikeCpp {
                    id: 10,
                    ui_camera_id: 1,
                    actor_idx: 0,
                    flags: 0,
                    chat_type: 0,
                },
                ConversationLineTemplateLikeCpp {
                    id: 11,
                    ui_camera_id: 2,
                    actor_idx: 1,
                    flags: 1,
                    chat_type: 0,
                },
                ConversationLineTemplateLikeCpp {
                    id: 99,
                    ..Default::default()
                },
            ],
            [
                ConversationActorRowLikeCpp {
                    conversation_id: 1,
                    conversation_actor_id: 7,
                    idx: 0,
                    active_player_object: 1,
                    ..Default::default()
                },
                ConversationActorRowLikeCpp {
                    conversation_id: 1,
                    conversation_actor_id: 8,
                    idx: 1,
                    creature_id: 500,
                    ..Default::default()
                },
                ConversationActorRowLikeCpp {
                    conversation_id: 1,
                    conversation_actor_id: 9,
                    idx: 2,
                    creature_id: 999,
                    ..Default::default()
                },
            ],
            [
                ConversationTemplateRowLikeCpp {
                    id: 1,
                    first_line_id: 11,
                    texture_kit_id: 42,
                    flags: 0,
                    script_name: String::new(),
                },
                ConversationTemplateRowLikeCpp {
                    id: 2,
                    first_line_id: 20,
                    texture_kit_id: 0,
                    flags: 0,
                    script_name: String::new(),
                },
            ],
            |id| id == 500,
            |_| false,
            |_| true,
        );
        assert!(store.get_line_template(99).is_none());
        let t1 = store.get_template(1).unwrap();
        assert_eq!(t1.first_line_id, 10);
        assert_eq!(
            t1.lines.iter().map(|l| l.id).collect::<Vec<_>>(),
            vec![10, 11]
        );
        assert_eq!(t1.actors.len(), 2);
        assert_eq!(
            t1.actors[0].data,
            ConversationActorDataLikeCpp::ActivePlayer
        );
        assert_eq!(
            t1.actors[1].data,
            ConversationActorDataLikeCpp::TalkingHead {
                creature_id: 500,
                creature_display_info_id: 0
            }
        );
        assert!(store.get_template(2).is_some());
    }
}
