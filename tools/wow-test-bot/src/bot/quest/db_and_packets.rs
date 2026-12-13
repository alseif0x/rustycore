// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Quest smoke DB state setup/verification and client packet builders.

use super::*;

pub(crate) fn reset_bot_quest_state(
    conn: &mut mysql::Conn,
    character_guid: u64,
    quest_id: u32,
) -> Result<()> {
    use mysql::prelude::Queryable;

    conn.exec_drop(
        "DELETE FROM character_queststatus WHERE guid = ? AND quest = ?",
        (character_guid, quest_id),
    )
    .map_err(|e| anyhow!("DELETE character_queststatus: {}", e))?;
    conn.exec_drop(
        "DELETE FROM character_queststatus_objectives WHERE guid = ? AND quest = ?",
        (character_guid, quest_id),
    )
    .map_err(|e| anyhow!("DELETE character_queststatus_objectives: {}", e))?;
    conn.exec_drop(
        "DELETE FROM character_queststatus_rewarded WHERE guid = ? AND quest = ?",
        (character_guid, quest_id),
    )
    .map_err(|e| anyhow!("DELETE character_queststatus_rewarded: {}", e))?;
    Ok(())
}
pub(crate) fn seed_bot_quest_objective_state(
    conn: &mut mysql::Conn,
    character_guid: u64,
    quest_id: u32,
    status: u8,
    rows: &[QuestObjectiveDbRow],
) -> Result<()> {
    use mysql::prelude::Queryable;

    let accept_time = chrono::Utc::now().timestamp();
    conn.exec_drop(
        "REPLACE INTO character_queststatus \
         (guid, quest, status, explored, acceptTime, endTime) VALUES (?, ?, ?, 0, ?, 0)",
        (character_guid, quest_id, status, accept_time),
    )
    .map_err(|e| anyhow!("REPLACE character_queststatus: {}", e))?;
    conn.exec_drop(
        "DELETE FROM character_queststatus_objectives WHERE guid = ? AND quest = ?",
        (character_guid, quest_id),
    )
    .map_err(|e| anyhow!("DELETE character_queststatus_objectives: {}", e))?;

    for row in rows.iter().filter(|row| row.data != 0) {
        conn.exec_drop(
            "REPLACE INTO character_queststatus_objectives \
             (guid, quest, objective, data) VALUES (?, ?, ?, ?)",
            (character_guid, quest_id, row.objective, row.data),
        )
        .map_err(|e| anyhow!("REPLACE character_queststatus_objectives: {}", e))?;
    }
    Ok(())
}
pub(crate) fn load_bot_quest_objectives(
    bot: &config::BotConfig,
    quest_id: u32,
) -> Result<Vec<QuestObjectiveDbRow>> {
    use mysql::prelude::Queryable;

    let characters_url = characters_db_url()?;
    let opts = mysql::Opts::from_url(&characters_url)
        .map_err(|e| anyhow!("Bad characters DB URL: {}", e))?;
    let mut conn =
        mysql::Conn::new(opts).map_err(|e| anyhow!("Connect to characters DB failed: {}", e))?;
    let mut rows: Vec<QuestObjectiveDbRow> = conn
        .exec_map(
            "SELECT objective, data FROM character_queststatus_objectives \
             WHERE guid = ? AND quest = ? ORDER BY objective",
            (bot.character_guid, quest_id),
            |(objective, data)| QuestObjectiveDbRow { objective, data },
        )
        .map_err(|e| anyhow!("SELECT character_queststatus_objectives: {}", e))?;
    rows.sort();
    Ok(rows)
}
pub(crate) fn verify_quest_accepted_in_db(
    bot: &config::BotConfig,
    quest_id: u32,
) -> Result<(bool, Option<u8>)> {
    use mysql::prelude::Queryable;

    let characters_url = characters_db_url()?;
    let opts = mysql::Opts::from_url(&characters_url)
        .map_err(|e| anyhow!("Bad characters DB URL: {}", e))?;
    let mut conn =
        mysql::Conn::new(opts).map_err(|e| anyhow!("Connect to characters DB failed: {}", e))?;

    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    let mut last_status = None;
    loop {
        let row: Option<(u8,)> = conn
            .exec_first(
                "SELECT status FROM character_queststatus WHERE guid = ? AND quest = ?",
                (bot.character_guid, quest_id),
            )
            .map_err(|e| anyhow!("SELECT accepted quest status: {}", e))?;
        if let Some((status,)) = row {
            last_status = Some(status);
            if status != 0 {
                return Ok((true, last_status));
            }
        }

        if std::time::Instant::now() >= deadline {
            return Ok((false, last_status));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
pub(crate) fn verify_quest_rewarded_in_db(
    bot: &config::BotConfig,
    quest_id: u32,
) -> Result<(bool, Option<u8>)> {
    use mysql::prelude::Queryable;

    let characters_url = characters_db_url()?;
    let opts = mysql::Opts::from_url(&characters_url)
        .map_err(|e| anyhow!("Bad characters DB URL: {}", e))?;
    let mut conn =
        mysql::Conn::new(opts).map_err(|e| anyhow!("Connect to characters DB failed: {}", e))?;

    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    loop {
        let rewarded: Option<(u32,)> = conn
            .exec_first(
                "SELECT quest FROM character_queststatus_rewarded WHERE guid = ? AND quest = ?",
                (bot.character_guid, quest_id),
            )
            .map_err(|e| anyhow!("SELECT rewarded quest status: {}", e))?;
        let level_row: Option<(u8,)> = conn
            .exec_first(
                "SELECT level FROM characters WHERE guid = ?",
                (bot.character_guid,),
            )
            .map_err(|e| anyhow!("SELECT character level after turn-in: {}", e))?;
        let last_level = level_row.map(|(level,)| level);
        if rewarded.is_some() {
            return Ok((true, last_level));
        }

        if std::time::Instant::now() >= deadline {
            return Ok((false, last_level));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
pub(crate) fn build_quest_giver_query_quest(packed_guid: &[u8], quest_id: u32) -> Vec<u8> {
    let mut data = Vec::with_capacity(packed_guid.len() + 5);
    data.extend_from_slice(packed_guid);
    data.extend_from_slice(&quest_id.to_le_bytes());
    data.push(0x80); // RespondToGiver=true, MSB-first WriteBit/ReadBit.
    data
}
pub(crate) fn build_quest_giver_accept_quest(packed_guid: &[u8], quest_id: u32) -> Vec<u8> {
    let mut data = Vec::with_capacity(packed_guid.len() + 5);
    data.extend_from_slice(packed_guid);
    data.extend_from_slice(&quest_id.to_le_bytes());
    data.push(0x00); // StartCheat=false, padded to one bit byte.
    data
}
/// `CMSG_QUEST_GIVER_COMPLETE_QUEST` (`0x3499`):
/// `PackedGuid QuestGiverGUID`, `uint32 QuestID`, `1 bit FromScript`.
pub(crate) fn build_quest_giver_complete_quest(packed_guid: &[u8], quest_id: u32) -> Vec<u8> {
    let mut data = Vec::with_capacity(packed_guid.len() + 5);
    data.extend_from_slice(packed_guid);
    data.extend_from_slice(&quest_id.to_le_bytes());
    data.push(0x00); // FromScript=false
    data
}
/// `CMSG_QUEST_GIVER_CHOOSE_REWARD` (`0x349A`):
/// `PackedGuid QuestGiverGUID`, `uint32 QuestID`, `QuestChoiceItem`
/// (2 bits `LootItemType` = 0, `ItemInstance`, `int32 Quantity`).
pub(crate) fn build_quest_giver_choose_reward(
    packed_guid: &[u8],
    quest_id: u32,
    choice_item_id: u32,
    choice_quantity: i32,
) -> Vec<u8> {
    let mut data = Vec::with_capacity(packed_guid.len() + 4 + 1 + 12 + 2 + 4);
    data.extend_from_slice(packed_guid);
    data.extend_from_slice(&quest_id.to_le_bytes());
    data.push(0x00); // LootItemType = 0 (2 bits, byte-aligned before ItemInstance)
    data.extend_from_slice(&(choice_item_id as i32).to_le_bytes()); // ItemID
    data.extend_from_slice(&0i32.to_le_bytes()); // RandomPropertiesSeed
    data.extend_from_slice(&0i32.to_le_bytes()); // RandomPropertiesID
    data.push(0x00); // HasItemBonus = false (1 bit + flush)
    data.push(0x00); // ItemModCount = 0 (6 bits + flush)
    data.extend_from_slice(&choice_quantity.to_le_bytes()); // Quantity
    data
}
