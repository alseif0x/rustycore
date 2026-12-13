// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Top-level opcode-to-summary dispatch for bot packet logging.

use super::*;

/// Parse packet based on opcode
pub fn parse_packet(opcode: u16, data: &[u8]) -> String {
    match opcode {
        0x2A1C => {
            if let Some(result) = parse_lfg_join_result(data) {
                format!(
                    "SMSG_LFG_JOIN_RESULT: {} ({}), detail: {} ({}), queue_id={}, wait={}s",
                    result.result,
                    lfg_result_to_string(result.result),
                    result.result_detail,
                    lfg_detail_to_string(result.result_detail),
                    result.queue_id,
                    result.wait_time
                )
            } else {
                format!("SMSG_LFG_JOIN_RESULT: <parse failed, {} bytes>", data.len())
            }
        }
        0x5AB6 => {
            if let Some(auth) = parse_auth_response(data) {
                format!(
                    "SMSG_AUTH_RESPONSE: result={}, has_data={}",
                    auth.result, auth.has_account_data
                )
            } else {
                format!("SMSG_AUTH_RESPONSE: <parse failed, {} bytes>", data.len())
            }
        }
        0x5AED => "SMSG_ENTER_ENCRYPTED_MODE".to_string(),
        0x3048 => "SMSG_AUTH_CHALLENGE".to_string(),
        // Opcodes verified against src/server/game/Server/Protocol/Opcodes.h.
        // The previous 0x2A24 → SMSG_LFG_PROPOSAL_UPDATE mapping was wrong:
        // 0x2A24 = SMSG_LFG_UPDATE_STATUS, 0x2A2D = SMSG_LFG_PROPOSAL_UPDATE.
        0x2A2D => format!("SMSG_LFG_PROPOSAL_UPDATE ({} bytes)", data.len()),
        0x2A24 => {
            if let Some(status) = parse_lfg_update_status(data) {
                format!(
                    "SMSG_LFG_UPDATE_STATUS: dungeon_id={}, status={}, reason={}, slots={}, suspended_players={}",
                    status.dungeon_id,
                    status.status,
                    status.reason,
                    status.slots_count,
                    status.suspended_players_count
                )
            } else {
                format!("SMSG_LFG_UPDATE_STATUS ({} bytes)", data.len())
            }
        }
        0x2A20 => {
            if let Some(status) = parse_lfg_queue_status(data) {
                format!(
                    "SMSG_LFG_QUEUE_STATUS: queue_id={}, dungeon_id={}, queued={}s, wait_avg={}s, wait_tank={}s, wait_healer={}s, wait_dps={}s, needs={}/{}/{}",
                    status.queue_id,
                    status.dungeon_id,
                    status.queued_time,
                    status.wait_time_avg,
                    status.wait_time_tank,
                    status.wait_time_healer,
                    status.wait_time_dps,
                    status.tanks_needed,
                    status.healers_needed,
                    status.dps_needed
                )
            } else {
                format!("SMSG_LFG_QUEUE_STATUS ({} bytes)", data.len())
            }
        }
        0x2A22 => format!("SMSG_LFG_READY_CHECK_UPDATE ({} bytes)", data.len()),
        0x2A36 => format!("SMSG_LFG_PARTY_INFO ({} bytes)", data.len()),
        0x2A37 => format!("SMSG_LFG_PLAYER_INFO ({} bytes)", data.len()),
        0x2A38 => format!("SMSG_LFG_PLAYER_REWARD ({} bytes)", data.len()),
        0x2A35 => format!("SMSG_LFG_BOOT_PLAYER ({} bytes)", data.len()),
        0x2A3A => format!("SMSG_LFG_READY_CHECK_RESULT ({} bytes)", data.len()),
        0x2683 => format!("SMSG_LOGOUT_RESPONSE ({} bytes)", data.len()),
        0x2684 => "SMSG_LOGOUT_COMPLETE".to_string(),
        0x26E5 => {
            if let Some(summary) = parse_log_xp_gain_summary(data) {
                format!(
                    "SMSG_LOG_XP_GAIN: victim=0x{:016X}{:016X}, original={}, reason={}, amount={}, group_bonus={}",
                    summary.victim_guid_high,
                    summary.victim_guid_low,
                    summary.original,
                    summary.reason,
                    summary.amount,
                    summary.group_bonus
                )
            } else {
                format!("SMSG_LOG_XP_GAIN: <parse failed, {} bytes>", data.len())
            }
        }
        0x293D => format!("SMSG_ATTACK_START ({} bytes)", data.len()),
        0x293E => {
            if let Some(summary) = parse_attack_stop_summary(data) {
                format!(
                    "SMSG_ATTACK_STOP: attacker=0x{:016X}{:016X}, victim=0x{:016X}{:016X}, now_dead={}",
                    summary.attacker_guid_high,
                    summary.attacker_guid_low,
                    summary.victim_guid_high,
                    summary.victim_guid_low,
                    summary.now_dead
                )
            } else {
                format!("SMSG_ATTACK_STOP: <parse failed, {} bytes>", data.len())
            }
        }
        0x2952 => {
            if let Some(summary) = parse_attacker_state_update_summary(data) {
                format!(
                    "SMSG_ATTACKER_STATE_UPDATE: attacker=0x{:016X}{:016X}, victim=0x{:016X}{:016X}, damage={}, original={}, over={}, victim_state={}, target_level={}",
                    summary.attacker_guid_high,
                    summary.attacker_guid_low,
                    summary.victim_guid_high,
                    summary.victim_guid_low,
                    summary.damage,
                    summary.original_damage,
                    summary.over_damage,
                    summary.victim_state,
                    summary.target_level
                )
            } else {
                format!(
                    "SMSG_ATTACKER_STATE_UPDATE: <parse failed, {} bytes>",
                    data.len()
                )
            }
        }
        0x26D1 => {
            if let Some(summary) = parse_health_update_summary(data) {
                format!(
                    "SMSG_HEALTH_UPDATE: guid=0x{:016X}{:016X}, health={}",
                    summary.guid_high, summary.guid_low, summary.health
                )
            } else {
                format!("SMSG_HEALTH_UPDATE: <parse failed, {} bytes>", data.len())
            }
        }
        0x2A32 => {
            let raw = data.first().copied().unwrap_or(0);
            let reason = raw >> 4;
            format!(
                "SMSG_LFG_TELEPORT_DENIED: reason={} ({}) raw=0x{:02X}",
                reason,
                teleport_denied_to_string(reason),
                raw
            )
        }
        0x26E9 => {
            if let Some(summary) = parse_level_up_info_summary(data) {
                format!("SMSG_LEVEL_UP_INFO: level={}", summary.level)
            } else {
                format!("SMSG_LEVEL_UP_INFO ({} bytes)", data.len())
            }
        }
        0x2A91 => format!("SMSG_QUEST_GIVER_STATUS_MULTIPLE ({} bytes)", data.len()),
        0x2A83 => {
            if let Some(summary) = parse_quest_complete_summary(data) {
                format!(
                    "SMSG_QUEST_GIVER_QUEST_COMPLETE: quest_id={} xp={} money={}",
                    summary.quest_id, summary.xp, summary.money
                )
            } else if data.len() >= 4 {
                let quest_id = u32::from_le_bytes(data[0..4].try_into().ok().unwrap_or([0; 4]));
                format!("SMSG_QUEST_GIVER_QUEST_COMPLETE: quest_id={}", quest_id)
            } else {
                format!("SMSG_QUEST_GIVER_QUEST_COMPLETE ({} bytes)", data.len())
            }
        }
        0x2A92 => {
            if let Some(details) = parse_quest_details_summary(data) {
                format!(
                    "SMSG_QUEST_GIVER_QUEST_DETAILS: quest_id={}",
                    details.quest_id
                )
            } else {
                format!("SMSG_QUEST_GIVER_QUEST_DETAILS ({} bytes)", data.len())
            }
        }
        0x2A93 => {
            if let Some(summary) = parse_quest_request_items_summary(data) {
                format!(
                    "SMSG_QUEST_GIVER_REQUEST_ITEMS: quest_id={} status_flags=0x{:X}",
                    summary.quest_id, summary.status_flags
                )
            } else {
                format!("SMSG_QUEST_GIVER_REQUEST_ITEMS ({} bytes)", data.len())
            }
        }
        0x2A94 => {
            if let Some(summary) = parse_quest_offer_reward_summary(data) {
                format!(
                    "SMSG_QUEST_GIVER_OFFER_REWARD_MESSAGE: quest_id={}",
                    summary.quest_id
                )
            } else {
                format!(
                    "SMSG_QUEST_GIVER_OFFER_REWARD_MESSAGE ({} bytes)",
                    data.len()
                )
            }
        }
        0x2A98 => {
            if let Some(offers) = parse_gossip_quest_offers(data) {
                let ids: Vec<u32> = offers.iter().map(|offer| offer.quest_id).collect();
                format!("SMSG_GOSSIP_MESSAGE: quests={:?}", ids)
            } else {
                format!("SMSG_GOSSIP_MESSAGE ({} bytes)", data.len())
            }
        }
        0x2A9A => {
            if let Some(offers) = parse_quest_list_offers(data) {
                let ids: Vec<u32> = offers.iter().map(|offer| offer.quest_id).collect();
                format!("SMSG_QUEST_GIVER_QUEST_LIST: quests={:?}", ids)
            } else {
                format!("SMSG_QUEST_GIVER_QUEST_LIST ({} bytes)", data.len())
            }
        }
        0x2A9B => format!("SMSG_QUEST_GIVER_STATUS ({} bytes)", data.len()),
        0x26DF => {
            if let Some(summary) = parse_trainer_list_summary(data) {
                format!(
                    "SMSG_TRAINER_LIST: trainer_id={} spells={}",
                    summary.trainer_id, summary.spell_count
                )
            } else {
                format!("SMSG_TRAINER_LIST ({} bytes)", data.len())
            }
        }
        0x2BAD => {
            if let Some(chat) = parse_chat_summary(data) {
                format!(
                    "SMSG_CHAT: type={} sender={:?} text={:?}",
                    chat.msg_type, chat.sender_name, chat.text
                )
            } else {
                format!("SMSG_CHAT: <parse failed, {} bytes>", data.len())
            }
        }
        _ => format!("Unknown opcode 0x{:04X} ({} bytes)", opcode, data.len()),
    }
}
