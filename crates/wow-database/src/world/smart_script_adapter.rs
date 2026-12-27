// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! MariaDB world loader for all 32 columns of `world.smart_scripts`
//! (Part-2 Wave P2.2b / #48).
//!
//! C++ anchor (`/home/server/woltk-trinity-legacy`):
//! - `AI/SmartScripts/SmartScriptMgr.cpp` (`SmartAIMgr::LoadSmartAIFromDB`,
//!   `WORLD_SEL_SMART_SCRIPTS`).

use anyhow::Result;

use crate::field_like_cpp::FieldRowLikeCpp;
use crate::result::collect_rows_like_cpp;
use crate::world::creature_text_adapter::SmartTalkDbRowLikeCpp;
use crate::{WorldDatabase, WorldStatements};

/// Complete 32-column decoded row from `world.smart_scripts`.
#[derive(Debug, Clone, PartialEq)]
pub struct SmartScriptDbRowLikeCpp {
    pub entry_or_guid: i64,
    pub source_type: u8,
    pub id: u32,
    pub link: u32,
    pub difficulties: Vec<u32>,
    pub event_type: u8,
    pub event_phase_mask: u32,
    pub event_chance: u32,
    pub event_flags: u32,
    pub event_params: [u32; 5],
    pub event_param_string: String,
    pub action_type: u8,
    pub action_params: [u32; 7],
    pub target_type: u8,
    pub target_params: [u32; 4],
    pub target_x: f32,
    pub target_y: f32,
    pub target_z: f32,
    pub target_o: f32,
}

impl SmartScriptDbRowLikeCpp {
    /// Extract a legacy `SmartTalkDbRowLikeCpp` projection when this row is a
    /// creature `SMART_ACTION_TALK` (`source_type == 0`, `action_type == 1`).
    #[must_use]
    pub fn as_smart_talk_row_like_cpp(&self) -> Option<SmartTalkDbRowLikeCpp> {
        const SMART_SCRIPT_TYPE_CREATURE: u8 = 0;
        const SMART_ACTION_TALK: u8 = 1;
        if self.source_type != SMART_SCRIPT_TYPE_CREATURE || self.action_type != SMART_ACTION_TALK {
            return None;
        }
        Some(SmartTalkDbRowLikeCpp {
            entry_or_guid: self.entry_or_guid,
            event_type: self.event_type,
            event_chance: self.event_chance.min(u32::from(u8::MAX)) as u8,
            event_flags: self.event_flags,
            text_group: self.action_params[0].min(u32::from(u8::MAX)) as u8,
            use_talk_target: self.action_params[2] != 0,
        })
    }
}

/// Parse TrinityCore's comma-separated `smart_scripts.Difficulties` string
/// (e.g. `""`, `"1,2"`, `" 14 , 15 "`) into difficulty IDs.
#[must_use]
pub fn parse_smart_difficulties_like_cpp(raw: &str) -> Vec<u32> {
    raw.split(',')
        .filter_map(|token| {
            let trimmed = token.trim();
            if trimmed.is_empty() {
                None
            } else {
                trimmed.parse::<u32>().ok()
            }
        })
        .collect()
}

/// Execute C++ `WORLD_SEL_SMART_SCRIPTS` (`SmartAIMgr::LoadSmartAIFromDB`)
/// and decode all 32 columns of `world.smart_scripts`.
pub async fn load_smart_script_rows_like_cpp(
    world_db: &WorldDatabase,
) -> Result<Vec<SmartScriptDbRowLikeCpp>> {
    let stmt = world_db.prepare(WorldStatements::SEL_SMART_SCRIPTS);
    let result = world_db.query(&stmt).await?;
    collect_rows_like_cpp(result, "smart_scripts", |row| {
        let difficulties_raw = row
            .get_string_like_cpp(4, "smart_scripts.Difficulties")
            .unwrap_or_default();
        let event_param_string = row
            .get_string_like_cpp(14, "smart_scripts.event_param_string")
            .unwrap_or_default();
        Ok(SmartScriptDbRowLikeCpp {
            entry_or_guid: row.get_like_cpp(0, "smart_scripts.entryorguid")?,
            source_type: row.get_like_cpp(1, "smart_scripts.source_type")?,
            id: row.get_like_cpp(2, "smart_scripts.id")?,
            link: row.get_like_cpp(3, "smart_scripts.link")?,
            difficulties: parse_smart_difficulties_like_cpp(&difficulties_raw),
            event_type: row.get_like_cpp(5, "smart_scripts.event_type")?,
            event_phase_mask: row.get_like_cpp(6, "smart_scripts.event_phase_mask")?,
            event_chance: row.get_like_cpp(7, "smart_scripts.event_chance")?,
            event_flags: row.get_like_cpp(8, "smart_scripts.event_flags")?,
            event_params: [
                row.get_like_cpp(9, "smart_scripts.event_param1")?,
                row.get_like_cpp(10, "smart_scripts.event_param2")?,
                row.get_like_cpp(11, "smart_scripts.event_param3")?,
                row.get_like_cpp(12, "smart_scripts.event_param4")?,
                row.get_like_cpp(13, "smart_scripts.event_param5")?,
            ],
            event_param_string,
            action_type: row.get_like_cpp(15, "smart_scripts.action_type")?,
            action_params: [
                row.get_like_cpp(16, "smart_scripts.action_param1")?,
                row.get_like_cpp(17, "smart_scripts.action_param2")?,
                row.get_like_cpp(18, "smart_scripts.action_param3")?,
                row.get_like_cpp(19, "smart_scripts.action_param4")?,
                row.get_like_cpp(20, "smart_scripts.action_param5")?,
                row.get_like_cpp(21, "smart_scripts.action_param6")?,
                row.get_like_cpp(22, "smart_scripts.action_param7")?,
            ],
            target_type: row.get_like_cpp(23, "smart_scripts.target_type")?,
            target_params: [
                row.get_like_cpp(24, "smart_scripts.target_param1")?,
                row.get_like_cpp(25, "smart_scripts.target_param2")?,
                row.get_like_cpp(26, "smart_scripts.target_param3")?,
                row.get_like_cpp(27, "smart_scripts.target_param4")?,
            ],
            target_x: row.get_like_cpp(28, "smart_scripts.target_x")?,
            target_y: row.get_like_cpp(29, "smart_scripts.target_y")?,
            target_z: row.get_like_cpp(30, "smart_scripts.target_z")?,
            target_o: row.get_like_cpp(31, "smart_scripts.target_o")?,
        })
    })
}

/// Decoded 10-column row from `world.creature_summon_groups` (`ObjectMgr::LoadTempSummons`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CreatureSummonGroupDbRowLikeCpp {
    pub summoner_id: u32,
    pub summoner_type: u8,
    pub group_id: u8,
    pub entry: u32,
    pub position_x: f32,
    pub position_y: f32,
    pub position_z: f32,
    pub orientation: f32,
    pub summon_type: u8,
    pub summon_time_ms: u32,
}

/// Execute `WorldStatements::SEL_CREATURE_SUMMON_GROUPS` (`ObjectMgr.cpp:2057`).
pub async fn load_creature_summon_group_rows_like_cpp(
    world_db: &WorldDatabase,
) -> Result<Vec<CreatureSummonGroupDbRowLikeCpp>> {
    let stmt = world_db.prepare(WorldStatements::SEL_CREATURE_SUMMON_GROUPS);
    let result = world_db.query(&stmt).await?;
    collect_rows_like_cpp(result, "creature_summon_groups", |row| {
        Ok(CreatureSummonGroupDbRowLikeCpp {
            summoner_id: row.get_like_cpp(0, "creature_summon_groups.summonerId")?,
            summoner_type: row.get_like_cpp(1, "creature_summon_groups.summonerType")?,
            group_id: row.get_like_cpp(2, "creature_summon_groups.groupId")?,
            entry: row.get_like_cpp(3, "creature_summon_groups.entry")?,
            position_x: row.get_like_cpp(4, "creature_summon_groups.position_x")?,
            position_y: row.get_like_cpp(5, "creature_summon_groups.position_y")?,
            position_z: row.get_like_cpp(6, "creature_summon_groups.position_z")?,
            orientation: row.get_like_cpp(7, "creature_summon_groups.orientation")?,
            summon_type: row.get_like_cpp(8, "creature_summon_groups.summonType")?,
            summon_time_ms: row.get_like_cpp(9, "creature_summon_groups.summonTime")?,
        })
    })
}

/// Decoded row from `world.conversation_line_template` (`ConversationDataStore.cpp:39`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConversationLineTemplateDbRowLikeCpp {
    pub id: u32,
    pub ui_camera_id: u32,
    pub actor_idx: u8,
    pub flags: u8,
    pub chat_type: u8,
}

/// Decoded row from `world.conversation_actors` (`ConversationDataStore.cpp:71`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConversationActorDbRowLikeCpp {
    pub conversation_id: u32,
    pub conversation_actor_id: u32,
    pub conversation_actor_guid: u64,
    pub idx: u16,
    pub creature_id: u32,
    pub creature_display_info_id: u32,
    pub no_actor_object: u8,
    pub active_player_object: u8,
}

/// Decoded row from `world.conversation_template` (`ConversationDataStore.cpp:215`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationTemplateDbRowLikeCpp {
    pub id: u32,
    pub first_line_id: u32,
    pub texture_kit_id: u32,
    pub flags: u8,
    pub script_name: String,
}

/// Execute `SEL_CONVERSATION_LINE_TEMPLATE`, `SEL_CONVERSATION_ACTORS`, and
/// `SEL_CONVERSATION_TEMPLATE` (`ConversationDataStore.cpp:39, 71, 215`).
pub async fn load_conversation_data_rows_like_cpp(
    world_db: &WorldDatabase,
) -> Result<(
    Vec<ConversationLineTemplateDbRowLikeCpp>,
    Vec<ConversationActorDbRowLikeCpp>,
    Vec<ConversationTemplateDbRowLikeCpp>,
)> {
    let line_stmt = world_db.prepare(WorldStatements::SEL_CONVERSATION_LINE_TEMPLATE);
    let lines = collect_rows_like_cpp(
        world_db.query(&line_stmt).await?,
        "conversation_line_template",
        |row| {
            Ok(ConversationLineTemplateDbRowLikeCpp {
                id: row.get_like_cpp(0, "conversation_line_template.Id")?,
                ui_camera_id: row.get_like_cpp(1, "conversation_line_template.UiCameraID")?,
                actor_idx: row.get_like_cpp(2, "conversation_line_template.ActorIdx")?,
                flags: row.get_like_cpp(3, "conversation_line_template.Flags")?,
                chat_type: row.get_like_cpp(4, "conversation_line_template.ChatType")?,
            })
        },
    )?;
    let actor_stmt = world_db.prepare(WorldStatements::SEL_CONVERSATION_ACTORS);
    let actors = collect_rows_like_cpp(
        world_db.query(&actor_stmt).await?,
        "conversation_actors",
        |row| {
            Ok(ConversationActorDbRowLikeCpp {
                conversation_id: row.get_like_cpp(0, "conversation_actors.ConversationId")?,
                conversation_actor_id: row
                    .get_like_cpp(1, "conversation_actors.ConversationActorId")?,
                conversation_actor_guid: row
                    .get_like_cpp(2, "conversation_actors.ConversationActorGuid")?,
                idx: row.get_like_cpp(3, "conversation_actors.Idx")?,
                creature_id: row.get_like_cpp(4, "conversation_actors.CreatureId")?,
                creature_display_info_id: row
                    .get_like_cpp(5, "conversation_actors.CreatureDisplayInfoId")?,
                no_actor_object: row.get_like_cpp(6, "conversation_actors.NoActorObject")?,
                active_player_object: row
                    .get_like_cpp(7, "conversation_actors.ActivePlayerObject")?,
            })
        },
    )?;
    let tpl_stmt = world_db.prepare(WorldStatements::SEL_CONVERSATION_TEMPLATE);
    let templates = collect_rows_like_cpp(
        world_db.query(&tpl_stmt).await?,
        "conversation_template",
        |row| {
            Ok(ConversationTemplateDbRowLikeCpp {
                id: row.get_like_cpp(0, "conversation_template.Id")?,
                first_line_id: row.get_like_cpp(1, "conversation_template.FirstLineId")?,
                texture_kit_id: row.get_like_cpp(2, "conversation_template.TextureKitId")?,
                flags: row.get_like_cpp(3, "conversation_template.Flags")?,
                script_name: row
                    .get_string_like_cpp(4, "conversation_template.ScriptName")
                    .unwrap_or_default(),
            })
        },
    )?;
    Ok((lines, actors, templates))
}

/// Raw row from `event_scripts` (`ObjectMgr::LoadScripts(SCRIPTS_EVENT)`).
#[derive(Debug, Clone, PartialEq)]
pub struct EventScriptDbRowLikeCpp {
    pub id: u32,
    pub delay: u32,
    pub command: u32,
    pub datalong: u32,
    pub datalong2: u32,
    pub dataint: i32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub o: f32,
}

/// Raw row from `event_script_names` (`ObjectMgr::LoadEventScripts`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventScriptNameDbRowLikeCpp {
    pub id: u32,
    pub script_name: String,
}

/// Load `event_scripts` and `event_script_names` rows (`ObjectMgr::LoadEventScripts`).
pub async fn load_event_script_rows_like_cpp(
    world_db: &WorldDatabase,
) -> Result<(
    Vec<EventScriptDbRowLikeCpp>,
    Vec<EventScriptNameDbRowLikeCpp>,
)> {
    let scripts_stmt = world_db.prepare(WorldStatements::SEL_EVENT_SCRIPTS);
    let scripts = collect_rows_like_cpp(
        world_db.query(&scripts_stmt).await?,
        "event_scripts",
        |row| {
            Ok(EventScriptDbRowLikeCpp {
                id: row.get_like_cpp(0, "event_scripts.id")?,
                delay: row.get_like_cpp(1, "event_scripts.delay")?,
                command: row.get_like_cpp(2, "event_scripts.command")?,
                datalong: row.get_like_cpp(3, "event_scripts.datalong")?,
                datalong2: row.get_like_cpp(4, "event_scripts.datalong2")?,
                dataint: row.get_like_cpp(5, "event_scripts.dataint")?,
                x: row.get_like_cpp(6, "event_scripts.x")?,
                y: row.get_like_cpp(7, "event_scripts.y")?,
                z: row.get_like_cpp(8, "event_scripts.z")?,
                o: row.get_like_cpp(9, "event_scripts.o")?,
            })
        },
    )?;
    let names_stmt = world_db.prepare(WorldStatements::SEL_EVENT_SCRIPT_NAMES);
    let names = collect_rows_like_cpp(
        world_db.query(&names_stmt).await?,
        "event_script_names",
        |row| {
            Ok(EventScriptNameDbRowLikeCpp {
                id: row.get_like_cpp(0, "event_script_names.Id")?,
                script_name: row
                    .get_string_like_cpp(1, "event_script_names.ScriptName")
                    .unwrap_or_default(),
            })
        },
    )?;
    Ok((scripts, names))
}

/// Raw row from `spell_scripts` (`ObjectMgr::LoadScripts(SCRIPTS_SPELL)`).
#[derive(Debug, Clone, PartialEq)]
pub struct SpellScriptDbRowLikeCpp {
    pub id: u32,
    pub delay: u32,
    pub command: u32,
    pub datalong: u32,
    pub datalong2: u32,
    pub dataint: i32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub o: f32,
    pub eff_index: u8,
}

/// Load `spell_scripts` rows (`ObjectMgr::LoadScripts(SCRIPTS_SPELL)`, `ObjectMgr.cpp:5572-5601`).
pub async fn load_spell_script_rows_like_cpp(
    world_db: &WorldDatabase,
) -> Result<Vec<SpellScriptDbRowLikeCpp>> {
    let stmt = world_db.prepare(WorldStatements::SEL_SPELL_SCRIPTS);
    collect_rows_like_cpp(world_db.query(&stmt).await?, "spell_scripts", |row| {
        Ok(SpellScriptDbRowLikeCpp {
            id: row.get_like_cpp(0, "spell_scripts.id")?,
            delay: row.get_like_cpp(1, "spell_scripts.delay")?,
            command: row.get_like_cpp(2, "spell_scripts.command")?,
            datalong: row.get_like_cpp(3, "spell_scripts.datalong")?,
            datalong2: row.get_like_cpp(4, "spell_scripts.datalong2")?,
            dataint: row.get_like_cpp(5, "spell_scripts.dataint")?,
            x: row.get_like_cpp(6, "spell_scripts.x")?,
            y: row.get_like_cpp(7, "spell_scripts.y")?,
            z: row.get_like_cpp(8, "spell_scripts.z")?,
            o: row.get_like_cpp(9, "spell_scripts.o")?,
            eff_index: row.get_like_cpp(10, "spell_scripts.effIndex")?,
        })
    })
}

/// Load `battlemaster_entry` (`entry -> bg_template`, C++ `BattlegroundMgr::LoadBattleMastersEntry`,
/// `BattlegroundMgr.cpp:598-634`).
pub async fn load_battlemaster_npc_entries_like_cpp(
    world_db: &WorldDatabase,
) -> Result<std::collections::HashMap<u32, u32>> {
    let stmt = world_db.prepare(WorldStatements::SEL_BATTLEMASTER_ENTRIES);
    let rows = collect_rows_like_cpp(world_db.query(&stmt).await?, "battlemaster_entry", |row| {
        let entry: u32 = row.get_like_cpp(0, "battlemaster_entry.entry")?;
        let bg_template: u32 = row.get_like_cpp(1, "battlemaster_entry.bg_template")?;
        Ok((entry, bg_template))
    })?;
    Ok(rows.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{StatementDef, WorldStatements};

    #[test]
    fn sel_smart_scripts_projects_all_32_cpp_columns() {
        let sql = WorldStatements::SEL_SMART_SCRIPTS.sql();
        let select_body = sql
            .strip_prefix("SELECT ")
            .and_then(|rest| rest.split(" FROM ").next())
            .expect("SELECT ... FROM");
        let cols: Vec<&str> = select_body.split(',').map(str::trim).collect();
        assert_eq!(cols.len(), 32);
        assert_eq!(cols[0], "entryorguid");
        assert_eq!(cols[4], "Difficulties");
        assert_eq!(cols[14], "event_param_string");
        assert_eq!(cols[15], "action_type");
        assert_eq!(cols[23], "target_type");
        assert_eq!(cols[31], "target_o");
    }

    #[test]
    fn sel_creature_summon_groups_projects_all_10_cpp_columns() {
        let sql = WorldStatements::SEL_CREATURE_SUMMON_GROUPS.sql();
        let body = sql
            .strip_prefix("SELECT ")
            .and_then(|rest| rest.split(" FROM ").next())
            .expect("SELECT ... FROM");
        let cols: Vec<&str> = body.split(',').map(str::trim).collect();
        assert_eq!(
            cols,
            vec![
                "summonerId",
                "summonerType",
                "groupId",
                "entry",
                "position_x",
                "position_y",
                "position_z",
                "orientation",
                "summonType",
                "summonTime",
            ]
        );
    }

    #[test]
    fn parse_smart_difficulties_handles_empty_whitespace_and_csv() {
        assert!(parse_smart_difficulties_like_cpp("").is_empty());
        assert!(parse_smart_difficulties_like_cpp(" , , ").is_empty());
        assert_eq!(parse_smart_difficulties_like_cpp("1,2"), vec![1, 2]);
        assert_eq!(
            parse_smart_difficulties_like_cpp(" 14 , 15 , bad , 16 "),
            vec![14, 15, 16]
        );
    }

    #[test]
    fn smart_talk_projection_filters_creature_talk_rows() {
        let mut row = SmartScriptDbRowLikeCpp {
            entry_or_guid: -42,
            source_type: 0,
            id: 1,
            link: 0,
            difficulties: Vec::new(),
            event_type: 4,
            event_phase_mask: 0,
            event_chance: 100,
            event_flags: 1,
            event_params: [0; 5],
            event_param_string: String::new(),
            action_type: 1,
            action_params: [3, 0, 1, 0, 0, 0, 0],
            target_type: 1,
            target_params: [0; 4],
            target_x: 0.0,
            target_y: 0.0,
            target_z: 0.0,
            target_o: 0.0,
        };
        let talk = row.as_smart_talk_row_like_cpp().expect("creature talk");
        assert_eq!(talk.entry_or_guid, -42);
        assert_eq!(talk.text_group, 3);
        assert!(talk.use_talk_target);

        row.action_type = 11;
        assert!(row.as_smart_talk_row_like_cpp().is_none());
    }

    #[test]
    fn sel_conversation_statements_project_cpp_columns() {
        let cols = |stmt: WorldStatements| -> Vec<String> {
            stmt.sql()
                .strip_prefix("SELECT ")
                .and_then(|rest| rest.split(" FROM ").next())
                .unwrap()
                .split(',')
                .map(|c| c.trim().to_string())
                .collect()
        };
        assert_eq!(
            cols(WorldStatements::SEL_CONVERSATION_LINE_TEMPLATE),
            ["Id", "UiCameraID", "ActorIdx", "Flags", "ChatType"]
        );
        assert_eq!(
            cols(WorldStatements::SEL_CONVERSATION_ACTORS),
            [
                "ConversationId",
                "ConversationActorId",
                "ConversationActorGuid",
                "Idx",
                "CreatureId",
                "CreatureDisplayInfoId",
                "NoActorObject",
                "ActivePlayerObject"
            ]
        );
        assert_eq!(
            cols(WorldStatements::SEL_CONVERSATION_TEMPLATE),
            ["Id", "FirstLineId", "TextureKitId", "Flags", "ScriptName"]
        );
        assert_eq!(
            cols(WorldStatements::SEL_EVENT_SCRIPTS),
            [
                "id",
                "delay",
                "command",
                "datalong",
                "datalong2",
                "dataint",
                "x",
                "y",
                "z",
                "o"
            ]
        );
        assert_eq!(
            cols(WorldStatements::SEL_EVENT_SCRIPT_NAMES),
            ["Id", "ScriptName"]
        );
        assert_eq!(
            cols(WorldStatements::SEL_SPELL_SCRIPTS),
            [
                "id",
                "delay",
                "command",
                "datalong",
                "datalong2",
                "dataint",
                "x",
                "y",
                "z",
                "o",
                "effIndex"
            ]
        );
        assert_eq!(
            cols(WorldStatements::SEL_BATTLEMASTER_ENTRIES),
            ["entry", "bg_template"]
        );
    }
}
