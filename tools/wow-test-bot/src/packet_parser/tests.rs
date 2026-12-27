// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use super::*;

/// `SMSG_CHAT` as `wow_packet::packets::chat::ChatPkt::write` lays it out.
fn chat_payload(msg_type: u8, sender: &str, text: &str) -> Vec<u8> {
    let mut data = vec![msg_type];
    data.extend_from_slice(&7u32.to_le_bytes()); // Language
    data.extend_from_slice(&[0x01, 0x00, 0x0F]); // sender: player 15
    data.extend_from_slice(&[0x00, 0x00]); // guild
    data.extend_from_slice(&[0x00, 0x00]); // account
    data.extend_from_slice(&[0x00, 0x00]); // target
    data.extend_from_slice(&[0u8; 20]); // addresses, achievement, time, spell
                                        // 11+11+5+7+12+15+4 = 65 bits, MSB first, padded to 9 bytes.
    let fields: [(u64, u32); 7] = [
        (sender.len() as u64, 11),
        (0, 11),
        (0, 5),
        (0, 7),
        (text.len() as u64, 12),
        (0, 15),
        (0, 4),
    ];
    let mut acc: u128 = 0;
    let mut nbits = 0u32;
    for (value, width) in fields {
        acc = (acc << width) | u128::from(value);
        nbits += width;
    }
    let padded = nbits.div_ceil(8) * 8;
    acc <<= padded - nbits;
    let bytes = acc.to_be_bytes();
    data.extend_from_slice(&bytes[16 - (padded / 8) as usize..]);
    data.extend_from_slice(sender.as_bytes());
    data.extend_from_slice(text.as_bytes());
    data
}

#[test]
fn smsg_chat_text_and_type_are_decoded() {
    let system = parse_chat_summary(&chat_payload(0, "", "Milestone reached: 1 kills!"))
        .expect("system chat");
    assert_eq!(system.msg_type, CHAT_MSG_SYSTEM);
    assert_eq!(system.text, "Milestone reached: 1 kills!");
    let say = parse_chat_summary(&chat_payload(1, "Testbot", "hello there")).expect("say");
    assert_eq!(say.msg_type, CHAT_MSG_SAY);
    assert_eq!(say.sender_name, "Testbot");
    assert_eq!(say.text, "hello there");
    assert!(parse_chat_summary(&chat_payload(1, "Testbot", "hi")[..40]).is_none());
    assert!(parse_packet(0x2BAD, &chat_payload(0, "", "x")).contains("text=\"x\""));
}

#[test]
fn chat_message_say_matches_the_server_reader_layout() {
    let payload = build_chat_message_say_payload(7, "hello");
    assert_eq!(&payload[..4], &7i32.to_le_bytes());
    // 11-bit length 5, IsSecure 0: 00000000 101|0|0000
    assert_eq!(&payload[4..6], &[0x00, 0xA0]);
    assert_eq!(&payload[6..], b"hello");
    let long = "x".repeat(300);
    let payload = build_chat_message_say_payload(1, &long);
    let len = (u16::from_be_bytes([payload[4], payload[5]]) >> 5) as usize;
    assert_eq!(len, 300);
    assert_eq!(payload.len(), 6 + 300);
}

fn attacker_state_update_payload(sub_damage: bool) -> Vec<u8> {
    let mut info = Vec::new();
    info.extend_from_slice(&2u32.to_le_bytes()); // HIT_INFO_NORMAL_SWING
    info.extend_from_slice(&[0x01, 0x00, 0x0E]); // player 14
    info.extend_from_slice(&[0x01, 0x01, 0x26, 0xA4]); // creature 38/high 164
    info.extend_from_slice(&1i32.to_le_bytes());
    info.extend_from_slice(&1i32.to_le_bytes());
    info.extend_from_slice(&(-1i32).to_le_bytes());
    info.push(u8::from(sub_damage));
    if sub_damage {
        info.extend_from_slice(&1i32.to_le_bytes()); // physical SchoolMask
        info.extend_from_slice(&1.0f32.to_le_bytes()); // FDamage
        info.extend_from_slice(&1i32.to_le_bytes()); // Damage
    }
    info.push(1); // VICTIM_STATE_HIT
    info.extend_from_slice(&0u32.to_le_bytes()); // attacker state
    info.extend_from_slice(&0u32.to_le_bytes()); // melee spell ID
    info.extend_from_slice(&[0, 1, 2]); // tuning type, target level, expansion
    info.extend_from_slice(&0i16.to_le_bytes());
    info.push(0); // target scaling level delta
    info.extend_from_slice(&0.0f32.to_le_bytes());
    info.extend_from_slice(&0.0f32.to_le_bytes());
    info.extend_from_slice(&0u32.to_le_bytes()); // health curve
    info.extend_from_slice(&0u32.to_le_bytes()); // flags
    info.extend_from_slice(&0i32.to_le_bytes()); // player content tuning
    info.extend_from_slice(&0i32.to_le_bytes()); // target content tuning

    let mut payload = vec![0]; // no advanced combat-log data
    payload.extend_from_slice(&(info.len() as u32).to_le_bytes());
    payload.extend_from_slice(&info);
    payload
}

fn log_xp_gain_payload() -> Vec<u8> {
    let mut payload = vec![
        0b0000_0101, // Victim low mask: bytes 0 and 2.
        0b0000_0010, // Victim high mask: byte 1.
        0xAA,
        0xBB,
        0xCC,
    ];
    payload.extend_from_slice(&240i32.to_le_bytes());
    payload.push(0);
    payload.extend_from_slice(&120i32.to_le_bytes());
    payload.extend_from_slice(&1.25f32.to_le_bytes());
    payload
}

#[test]
fn attack_stop_parser_matches_cpp_wire_layout() {
    let mut payload = vec![0x01, 0x00, 0x0E];
    payload.extend_from_slice(&[0x01, 0x01, 0x26, 0xA4]);
    payload.push(0x80);

    assert_eq!(
        parse_attack_stop_summary(&payload),
        Some(AttackStopSummary {
            attacker_guid_low: 14,
            attacker_guid_high: 0,
            victim_guid_low: 38,
            victim_guid_high: 164,
            now_dead: true,
        })
    );
    assert!(parse_attack_stop_summary(&payload[..payload.len() - 1]).is_none());
    assert!(parse_attack_stop_summary(&[payload, vec![0]].concat()).is_none());
}

#[test]
fn attacker_state_update_parser_matches_cpp_wire_layout() {
    let payload = attacker_state_update_payload(true);

    assert_eq!(
        parse_attacker_state_update_summary(&payload),
        Some(AttackerStateUpdateSummary {
            attacker_guid_low: 14,
            attacker_guid_high: 0,
            victim_guid_low: 38,
            victim_guid_high: 164,
            hit_info: 2,
            damage: 1,
            original_damage: 1,
            over_damage: -1,
            victim_state: 1,
            target_level: 1,
        })
    );
    assert_eq!(
        parse_attacker_state_update_summary(&attacker_state_update_payload(false)),
        parse_attacker_state_update_summary(&payload),
        "the current Rust no-SubDmg packet and the C++ melee SubDmg packet must decode equivalently"
    );
    assert!(parse_attacker_state_update_summary(&payload[..payload.len() - 1]).is_none());
    assert!(parse_attacker_state_update_summary(&[payload, vec![0]].concat()).is_none());
}

#[test]
fn health_update_parser_matches_cpp_wire_layout() {
    let mut payload = vec![0x01, 0x00, 0x0E];
    payload.extend_from_slice(&83i64.to_le_bytes());

    assert_eq!(
        parse_health_update_summary(&payload),
        Some(HealthUpdateSummary {
            guid_low: 14,
            guid_high: 0,
            health: 83,
        })
    );
    assert!(parse_health_update_summary(&payload[..payload.len() - 1]).is_none());
    assert!(parse_health_update_summary(&[payload, vec![0]].concat()).is_none());
}

#[test]
fn log_xp_gain_parser_matches_cpp_wire_layout() {
    let payload = log_xp_gain_payload();

    assert_eq!(
        parse_log_xp_gain_summary(&payload),
        Some(LogXpGainSummary {
            victim_guid_low: 0x00BB_00AA,
            victim_guid_high: 0x0000_CC00,
            original: 240,
            reason: 0,
            amount: 120,
            group_bonus: 1.25,
        })
    );
    assert_eq!(
        parse_packet(0x26E5, &payload),
        "SMSG_LOG_XP_GAIN: victim=0x000000000000CC000000000000BB00AA, original=240, reason=0, amount=120, group_bonus=1.25"
    );
}

#[test]
fn log_xp_gain_parser_rejects_every_truncated_prefix() {
    let payload = log_xp_gain_payload();

    for len in 0..payload.len() {
        assert!(
            parse_log_xp_gain_summary(&payload[..len]).is_none(),
            "accepted truncated payload of {len} bytes"
        );
    }
}

#[test]
fn log_xp_gain_parser_rejects_trailing_bytes() {
    let mut payload = log_xp_gain_payload();
    payload.push(0xFF);

    assert!(parse_log_xp_gain_summary(&payload).is_none());
    assert_eq!(
        parse_packet(0x26E5, &payload),
        format!("SMSG_LOG_XP_GAIN: <parse failed, {} bytes>", payload.len())
    );
}
