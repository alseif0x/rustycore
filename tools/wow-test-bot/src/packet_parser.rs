//! Packet parsers for SMSG opcodes
//! Decodes server-to-client packets into structured data

use tracing::debug;

mod dispatch;
pub use self::dispatch::parse_packet;

/// Parsed SMSG_LFG_JOIN_RESULT
#[derive(Debug, Clone)]
pub struct LfgJoinResult {
    pub result: u8,
    pub result_detail: u8,
    pub queue_id: u32,
    pub wait_time: u32,
    pub queue_length: u32,
}

/// Parsed SMSG_LFG_PLAYER_INFO
#[derive(Debug, Clone)]
pub struct LfgPlayerInfo {
    pub queue_id: u32,
    pub dungeon_id: u32,
    pub status: u8,
}

#[derive(Debug, Clone)]
pub struct LfgQueueStatus {
    pub queue_id: u32,
    pub dungeon_id: u32,
    pub queued_time: u32,
    pub wait_time_avg: u32,
    pub wait_time_tank: u32,
    pub wait_time_healer: u32,
    pub wait_time_dps: u32,
    pub tanks_needed: u8,
    pub healers_needed: u8,
    pub dps_needed: u8,
}

#[derive(Debug, Clone)]
pub struct LfgUpdateStatus {
    pub dungeon_id: u32,
    pub status: u8,
    pub reason: u8,
    pub slots_count: usize,
    pub suspended_players_count: usize,
}

/// Parsed SMSG_AUTH_RESPONSE
#[derive(Debug, Clone)]
pub struct AuthResponse {
    pub result: u8,
    pub has_account_data: bool,
}

#[derive(Debug, Clone)]
pub struct QuestOffer {
    pub quest_id: u32,
    pub title: String,
}

#[derive(Debug, Clone)]
pub struct QuestDetailsSummary {
    pub quest_id: u32,
}

#[derive(Debug, Clone)]
pub struct QuestRequestItemsSummary {
    pub quest_id: u32,
    pub status_flags: u32,
}

#[derive(Debug, Clone)]
pub struct TrainerListSummary {
    pub trainer_id: i32,
    pub spell_count: u32,
}

/// Parsed `SMSG_LOG_XP_GAIN` values.
#[derive(Debug, Clone, PartialEq)]
pub struct LogXpGainSummary {
    pub victim_guid_low: u64,
    pub victim_guid_high: u64,
    pub original: i32,
    pub reason: u8,
    pub amount: i32,
    pub group_bonus: f32,
}

/// Parsed `SMSG_ATTACK_STOP` values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttackStopSummary {
    pub attacker_guid_low: u64,
    pub attacker_guid_high: u64,
    pub victim_guid_low: u64,
    pub victim_guid_high: u64,
    pub now_dead: bool,
}

/// Parsed `SMSG_ATTACKER_STATE_UPDATE` values used by the live combat smoke.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttackerStateUpdateSummary {
    pub attacker_guid_low: u64,
    pub attacker_guid_high: u64,
    pub victim_guid_low: u64,
    pub victim_guid_high: u64,
    pub hit_info: u32,
    pub damage: i32,
    pub original_damage: i32,
    pub over_damage: i32,
    pub victim_state: u8,
    pub target_level: u8,
}

/// Parsed `SMSG_HEALTH_UPDATE` values used by the live combat smoke.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthUpdateSummary {
    pub guid_low: u64,
    pub guid_high: u64,
    pub health: i64,
}

/// Decode a TC 9.x packed ObjectGuid (`u8 lowMask | u8 highMask | <packed bytes>`).
/// Returns the number of bytes consumed plus the low/high u64 components.
pub fn parse_packed_guid(data: &[u8]) -> Option<(usize, u64, u64)> {
    if data.len() < 2 {
        return None;
    }
    let low_mask = data[0];
    let high_mask = data[1];
    let mut pos = 2usize;
    let mut low: u64 = 0;
    let mut high: u64 = 0;
    for i in 0..8 {
        if low_mask & (1 << i) != 0 {
            if pos >= data.len() {
                return None;
            }
            low |= (data[pos] as u64) << (i * 8);
            pos += 1;
        }
    }
    for i in 0..8 {
        if high_mask & (1 << i) != 0 {
            if pos >= data.len() {
                return None;
            }
            high |= (data[pos] as u64) << (i * 8);
            pos += 1;
        }
    }
    Some((pos, low, high))
}

/// Decode `WorldPackets::Combat::AttackStop` in the C++ wire order:
/// attacker GUID, victim GUID, then the MSB-first `NowDead` bit.
pub fn parse_attack_stop_summary(data: &[u8]) -> Option<AttackStopSummary> {
    let (attacker_len, attacker_guid_low, attacker_guid_high) = parse_packed_guid(data)?;
    let (victim_len, victim_guid_low, victim_guid_high) =
        parse_packed_guid(data.get(attacker_len..)?)?;
    let bit_offset = attacker_len.checked_add(victim_len)?;
    let now_dead_byte = *data.get(bit_offset)?;
    if data.len() != bit_offset + 1 {
        return None;
    }
    Some(AttackStopSummary {
        attacker_guid_low,
        attacker_guid_high,
        victim_guid_low,
        victim_guid_high,
        now_dead: now_dead_byte & 0x80 != 0,
    })
}

/// Decode the basic-log `WorldPackets::Combat::AttackerStateUpdate` shape.
///
/// The represented writer now always emits `SubDmg` like C++
/// `Unit::SendAttackStateUpdate` (`Unit.cpp:5473-5479`), but older captures and
/// this parser's acceptance cases still carry the previous Rust shape without
/// it. Accept both and skip every C++ hit-info-gated field before the fixed
/// ContentTuning tail.
pub fn parse_attacker_state_update_summary(data: &[u8]) -> Option<AttackerStateUpdateSummary> {
    // `CombatLogServerPacket::WriteLogDataBit(false)` + FlushBits, followed by
    // uint32 attackRoundInfo size and the attackRoundInfo bytes.
    if data.len() < 5 || data[0] != 0 {
        return None;
    }
    let info_len = usize::try_from(read_u32(data, 1)?).ok()?;
    if info_len != data.len().checked_sub(5)? {
        return None;
    }
    let info = data.get(5..)?;
    let mut pos = 0usize;
    let hit_info = read_u32(info, pos)?;
    pos += 4;
    let (attacker_len, attacker_guid_low, attacker_guid_high) =
        parse_packed_guid(info.get(pos..)?)?;
    pos += attacker_len;
    let (victim_len, victim_guid_low, victim_guid_high) = parse_packed_guid(info.get(pos..)?)?;
    pos += victim_len;
    let damage = read_i32(info, pos)?;
    pos += 4;
    let original_damage = read_i32(info, pos)?;
    pos += 4;
    let over_damage = read_i32(info, pos)?;
    pos += 4;
    let sub_damage_present = *info.get(pos)?;
    pos += 1;
    match sub_damage_present {
        0 => {}
        1 => {
            // SchoolMask, FDamage, Damage.
            pos = checked_skip(info, pos, 12)?;
            if hit_info & (0x0000_0020 | 0x0000_0040) != 0 {
                pos = checked_skip(info, pos, 4)?; // Absorbed
            }
            if hit_info & (0x0000_0080 | 0x0000_0100) != 0 {
                pos = checked_skip(info, pos, 4)?; // Resisted
            }
        }
        _ => return None,
    }
    let victim_state = *info.get(pos)?;
    pos += 1;
    read_u32(info, pos)?; // attacker state
    pos += 4;
    read_u32(info, pos)?; // melee spell ID
    pos += 4;

    if hit_info & 0x0000_2000 != 0 {
        pos = checked_skip(info, pos, 4)?; // BlockAmount
    }
    if hit_info & 0x0080_0000 != 0 {
        pos = checked_skip(info, pos, 4)?; // RageGained
    }
    if hit_info & 0x0000_0001 != 0 {
        // UnkState: one uint32, ten floats, one uint32.
        pos = checked_skip(info, pos, 48)?;
    }
    if hit_info & (0x0000_2000 | 0x0000_1000) != 0 {
        pos = checked_skip(info, pos, 4)?; // trailing Unk float
    }

    // ContentTuning: type, target level, expansion, two deltas, two item
    // levels, curve ID, flags, and the two content-tuning IDs (30 bytes).
    if info.len().checked_sub(pos)? != 30 {
        return None;
    }
    let target_level = *info.get(pos + 1)?;

    Some(AttackerStateUpdateSummary {
        attacker_guid_low,
        attacker_guid_high,
        victim_guid_low,
        victim_guid_high,
        hit_info,
        damage,
        original_damage,
        over_damage,
        victim_state,
        target_level,
    })
}

fn checked_skip(data: &[u8], pos: usize, count: usize) -> Option<usize> {
    let end = pos.checked_add(count)?;
    data.get(pos..end)?;
    Some(end)
}

/// Decode `WorldPackets::Combat::HealthUpdate`: packed GUID then int64 health.
pub fn parse_health_update_summary(data: &[u8]) -> Option<HealthUpdateSummary> {
    let (guid_len, guid_low, guid_high) = parse_packed_guid(data)?;
    if data.len() != guid_len.checked_add(8)? {
        return None;
    }
    let health = i64::from_le_bytes(data.get(guid_len..)?.try_into().ok()?);
    Some(HealthUpdateSummary {
        guid_low,
        guid_high,
        health,
    })
}

fn read_u32(data: &[u8], pos: usize) -> Option<u32> {
    if pos + 4 > data.len() {
        return None;
    }
    Some(u32::from_le_bytes([
        data[pos],
        data[pos + 1],
        data[pos + 2],
        data[pos + 3],
    ]))
}

fn read_i32(data: &[u8], pos: usize) -> Option<i32> {
    read_u32(data, pos).map(|v| v as i32)
}

pub fn parse_gossip_id(data: &[u8]) -> Option<i32> {
    let (pos, _low, _high) = parse_packed_guid(data)?;
    read_i32(data, pos)
}

/// The fields of `SMSG_CHAT` a QA scenario asserts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatSummary {
    /// `ChatMsg` (`SlashCmd`): 0 = system, 1 = say, ...
    pub msg_type: u8,
    pub sender_guid_low: u64,
    pub sender_name: String,
    pub text: String,
}

/// `CHAT_MSG_SYSTEM`.
pub const CHAT_MSG_SYSTEM: u8 = 0;
/// `CHAT_MSG_SAY`.
pub const CHAT_MSG_SAY: u8 = 1;

/// Decode `SMSG_CHAT` (C++ `WorldPackets::Chat::Chat::Write`, as RustyCore's
/// `wow_packet::packets::chat::ChatPkt` writes it): SlashCmd, language, four
/// packed GUIDs, two virtual addresses, achievement, display time and spell,
/// then the bit-packed lengths, the flags, four bits, and the strings.
pub fn parse_chat_summary(data: &[u8]) -> Option<ChatSummary> {
    let msg_type = *data.first()?;
    let mut pos = 1 + 4; // SlashCmd, Language
    let (sender_guid_size, sender_guid_low, _sender_guid_high) =
        parse_packed_guid(data.get(pos..)?)?;
    pos += sender_guid_size;
    for _ in 0..3 {
        // SenderGuild, SenderAccount, Target
        let (size, _, _) = parse_packed_guid(data.get(pos..)?)?;
        pos += size;
    }
    pos += 4 + 4 + 4 + 4 + 4; // virtual addresses, AchievementID, DisplayTime, SpellID
    let mut bits = BitReader::new(data, pos);
    let sender_len = bits.read_bits(11)? as usize;
    let target_len = bits.read_bits(11)? as usize;
    let prefix_len = bits.read_bits(5)? as usize;
    let channel_len = bits.read_bits(7)? as usize;
    let text_len = bits.read_bits(12)? as usize;
    bits.read_bits(15)?; // ChatFlags
    bits.read_bits(4)?; // HideChatLog, FakeSenderName, Unused_801, ChannelGUID
    let mut pos = bits.flushed_pos();
    let mut string = |len: usize| -> Option<String> {
        let bytes = data.get(pos..pos.checked_add(len)?)?;
        pos += len;
        Some(String::from_utf8_lossy(bytes).into_owned())
    };
    let sender_name = string(sender_len)?;
    string(target_len)?;
    string(prefix_len)?;
    string(channel_len)?;
    let text = string(text_len)?;
    Some(ChatSummary {
        msg_type,
        sender_guid_low,
        sender_name,
        text,
    })
}

/// `CMSG_CHAT_MESSAGE_SAY` (C++ `WorldPackets::Chat::ChatMessage::Read`):
/// int32 Language, 11 bits text length, 1 bit IsSecure, flush, text.
pub fn build_chat_message_say_payload(language: i32, text: &str) -> Vec<u8> {
    let len = text.len().min(0x7FF) as u16;
    // 11-bit length, IsSecure = false, then 4 padding bits to the byte.
    let packed = len << 5;
    let mut payload = Vec::with_capacity(6 + text.len());
    payload.extend_from_slice(&language.to_le_bytes());
    payload.extend_from_slice(&packed.to_be_bytes());
    payload.extend_from_slice(&text.as_bytes()[..usize::from(len)]);
    payload
}

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bit_pos: u8,
    bit_buf: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8], pos: usize) -> Self {
        Self {
            data,
            pos,
            bit_pos: 0,
            bit_buf: 0,
        }
    }

    fn read_bit(&mut self) -> Option<bool> {
        if self.bit_pos == 0 {
            self.bit_buf = *self.data.get(self.pos)?;
            self.pos += 1;
            self.bit_pos = 8;
        }
        self.bit_pos -= 1;
        Some((self.bit_buf >> self.bit_pos) & 1 == 1)
    }

    fn read_bits(&mut self, n: u8) -> Option<u32> {
        let mut value = 0u32;
        for _ in 0..n {
            value = (value << 1) | u32::from(self.read_bit()?);
        }
        Some(value)
    }

    fn flushed_pos(self) -> usize {
        self.pos
    }
}

fn parse_quest_offer(data: &[u8], mut pos: usize) -> Option<(usize, QuestOffer)> {
    let quest_id = read_u32(data, pos)?;
    pos += 4;
    pos += 4; // ContentTuningID
    pos += 4; // QuestType
    pos += 4; // QuestLevel
    pos += 4; // QuestMaxScalingLevel
    pos += 4; // QuestFlags
    pos += 4; // QuestFlagsEx
    if pos > data.len() {
        return None;
    }

    let mut bits = BitReader::new(data, pos);
    bits.read_bit()?; // Repeatable
    bits.read_bit()?; // Important
    let title_len = bits.read_bits(9)? as usize;
    pos = bits.flushed_pos();

    let title_bytes = data.get(pos..pos + title_len)?;
    pos += title_len;
    let title = String::from_utf8_lossy(title_bytes).to_string();
    Some((pos, QuestOffer { quest_id, title }))
}

pub fn parse_gossip_quest_offers(data: &[u8]) -> Option<Vec<QuestOffer>> {
    let (mut pos, _low, _high) = parse_packed_guid(data)?;
    pos += 4; // GossipID
    pos += 4; // FriendshipFactionID
    let option_count = usize::try_from(read_i32(data, pos)?).ok()?;
    pos += 4;
    let quest_count = usize::try_from(read_i32(data, pos)?).ok()?;
    pos += 4;
    if pos > data.len() {
        return None;
    }

    let mut bits = BitReader::new(data, pos);
    let has_text_id = bits.read_bit()?;
    let has_broadcast_text_id = bits.read_bit()?;
    pos = bits.flushed_pos();

    for _ in 0..option_count {
        pos += 4; // GossipOptionID
        pos += 1; // OptionNpc
        pos += 1; // OptionFlags
        pos += 4; // OptionCost
        pos += 4; // OptionLanguage
        pos += 4; // Flags
        pos += 4; // OrderIndex
        if pos > data.len() {
            return None;
        }

        let mut option_bits = BitReader::new(data, pos);
        let text_len = option_bits.read_bits(12)? as usize;
        let confirm_len = option_bits.read_bits(12)? as usize;
        option_bits.read_bits(2)?; // Status
        let has_spell_id = option_bits.read_bit()?;
        let has_override_icon_id = option_bits.read_bit()?;
        pos = option_bits.flushed_pos();

        let items_count = usize::try_from(read_i32(data, pos)?).ok()?;
        pos += 4;
        pos += items_count.saturating_mul(4); // Current Rust writer only emits zero items.
        pos += text_len;
        pos += confirm_len;
        if has_spell_id {
            pos += 4;
        }
        if has_override_icon_id {
            pos += 4;
        }
        if pos > data.len() {
            return None;
        }
    }

    if has_text_id {
        pos += 4;
    }
    if has_broadcast_text_id {
        pos += 4;
    }
    if pos > data.len() {
        return None;
    }

    let mut quests = Vec::with_capacity(quest_count);
    for _ in 0..quest_count {
        let (next, quest) = parse_quest_offer(data, pos)?;
        quests.push(quest);
        pos = next;
    }
    Some(quests)
}

pub fn parse_quest_list_offers(data: &[u8]) -> Option<Vec<QuestOffer>> {
    let (mut pos, _low, _high) = parse_packed_guid(data)?;
    pos += 4; // GreetEmoteDelay
    pos += 4; // GreetEmoteType
    let quest_count = read_u32(data, pos)? as usize;
    pos += 4;
    if pos > data.len() {
        return None;
    }

    let mut bits = BitReader::new(data, pos);
    let greeting_len = bits.read_bits(11)? as usize;
    pos = bits.flushed_pos();

    let mut quests = Vec::with_capacity(quest_count);
    for _ in 0..quest_count {
        let (next, quest) = parse_quest_offer(data, pos)?;
        quests.push(quest);
        pos = next;
    }
    data.get(pos..pos + greeting_len)?;
    Some(quests)
}

pub fn parse_quest_details_summary(data: &[u8]) -> Option<QuestDetailsSummary> {
    let (mut pos, _low, _high) = parse_packed_guid(data)?;
    let (inform_guid_len, _low, _high) = parse_packed_guid(data.get(pos..)?)?;
    pos += inform_guid_len;
    let quest_id = read_u32(data, pos)?;
    Some(QuestDetailsSummary { quest_id })
}

pub fn parse_quest_request_items_summary(data: &[u8]) -> Option<QuestRequestItemsSummary> {
    let (mut pos, _low, _high) = parse_packed_guid(data)?;
    pos += 4; // GiverCreatureID
    let quest_id = read_u32(data, pos)?;
    pos += 4;
    pos += 4; // CompEmoteDelay
    pos += 4; // CompEmoteType
    pos += 12; // QuestFlags[3]
    pos += 4; // SuggestedPartyMembers
    pos += 4; // MoneyToGet
    let collect_count = read_i32(data, pos)?.max(0) as usize;
    pos += 4;
    let currency_count = read_i32(data, pos)?.max(0) as usize;
    pos += 4;
    let status_flags = read_u32(data, pos)?;
    pos += 4;
    pos += collect_count.checked_mul(12)?;
    pos += currency_count.checked_mul(8)?;
    data.get(pos)?;
    Some(QuestRequestItemsSummary {
        quest_id,
        status_flags,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestOfferRewardSummary {
    pub quest_id: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestCompleteSummary {
    pub quest_id: u32,
    pub xp: u32,
    pub money: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelUpInfoSummary {
    pub level: u8,
}

pub fn parse_quest_offer_reward_summary(data: &[u8]) -> Option<QuestOfferRewardSummary> {
    let (mut pos, _low, _high) = parse_packed_guid(data)?;
    pos += 4; // QuestGiverCreatureID
    let quest_id = read_u32(data, pos)?;
    Some(QuestOfferRewardSummary { quest_id })
}

pub fn parse_quest_complete_summary(data: &[u8]) -> Option<QuestCompleteSummary> {
    let quest_id = read_u32(data, 0)?;
    let xp = read_u32(data, 4)?;
    let money = i64::from_le_bytes(data.get(8..16)?.try_into().ok()?);
    Some(QuestCompleteSummary {
        quest_id,
        xp,
        money,
    })
}

pub fn parse_level_up_info_summary(data: &[u8]) -> Option<LevelUpInfoSummary> {
    let level = read_i32(data, 0)?;
    let level = u8::try_from(level).ok()?;
    Some(LevelUpInfoSummary { level })
}

pub fn parse_trainer_list_summary(data: &[u8]) -> Option<TrainerListSummary> {
    let (mut pos, _low, _high) = parse_packed_guid(data)?;
    pos += 4; // TrainerType
    let trainer_id = read_i32(data, pos)?;
    pos += 4;
    let spell_count_i32 = read_i32(data, pos)?;
    let spell_count = u32::try_from(spell_count_i32).ok()?;
    Some(TrainerListSummary {
        trainer_id,
        spell_count,
    })
}

/// Parse `SMSG_LOG_XP_GAIN` (opcode `0x26E5`).
///
/// Wire layout follows TrinityCore
/// `src/server/game/Server/Packets/CharacterPackets.cpp::LogXPGain::Write`:
/// `PackedGuid Victim`, `int32 Original`, `uint8 Reason`, `int32 Amount`,
/// `float GroupBonus`.
pub fn parse_log_xp_gain_summary(data: &[u8]) -> Option<LogXpGainSummary> {
    let (mut pos, victim_guid_low, victim_guid_high) = parse_packed_guid(data)?;

    // LogXPGain::Write has no optional or trailing fields after the packed GUID.
    if data.len().checked_sub(pos)? != 4 + 1 + 4 + 4 {
        return None;
    }

    let original = read_i32(data, pos)?;
    pos += 4;
    let reason = *data.get(pos)?;
    pos += 1;
    let amount = read_i32(data, pos)?;
    pos += 4;
    let group_bonus = f32::from_bits(read_u32(data, pos)?);

    Some(LogXpGainSummary {
        victim_guid_low,
        victim_guid_high,
        original,
        reason,
        amount,
        group_bonus,
    })
}

fn skip_ride_ticket(data: &[u8]) -> Option<usize> {
    let (mut pos, _guid_low, _guid_high) = parse_packed_guid(data)?;
    if pos + 4 + 4 + 8 + 1 > data.len() {
        return None;
    }
    pos += 4; // Id
    pos += 4; // Type
    pos += 8; // Time
    pos += 1; // Unknown925 bit + FlushBits
    Some(pos)
}

pub fn parse_lfg_queue_status(data: &[u8]) -> Option<LfgQueueStatus> {
    let mut pos = skip_ride_ticket(data)?;
    if pos + 31 > data.len() {
        return None;
    }
    let queue_id = read_u32(data, pos)?;
    pos += 4;
    let dungeon_id = read_u32(data, pos)?;
    pos += 4;
    let wait_time_avg = read_u32(data, pos)?;
    pos += 4;
    let wait_time_tank = read_u32(data, pos)?;
    pos += 4;
    let tanks_needed = data[pos];
    pos += 1;
    let wait_time_healer = read_u32(data, pos)?;
    pos += 4;
    let healers_needed = data[pos];
    pos += 1;
    let wait_time_dps = read_u32(data, pos)?;
    pos += 4;
    let dps_needed = data[pos];
    pos += 1;
    let queued_time = read_u32(data, pos)?;
    Some(LfgQueueStatus {
        queue_id,
        dungeon_id,
        queued_time,
        wait_time_avg,
        wait_time_tank,
        wait_time_healer,
        wait_time_dps,
        tanks_needed,
        healers_needed,
        dps_needed,
    })
}

pub fn parse_lfg_update_status(data: &[u8]) -> Option<LfgUpdateStatus> {
    let mut pos = skip_ride_ticket(data)?;
    if pos + 14 > data.len() {
        return None;
    }
    let status = data[pos];
    pos += 1;
    let reason = data[pos];
    pos += 1;
    let slots_count = read_u32(data, pos)? as usize;
    pos += 4;
    let _requested_roles = data[pos];
    pos += 1;
    let suspended_count = read_u32(data, pos)? as usize;
    pos += 4;
    let dungeon_id = read_u32(data, pos)?;
    pos += 4;
    if pos + slots_count.saturating_mul(4) > data.len() {
        return None;
    }
    Some(LfgUpdateStatus {
        dungeon_id,
        status,
        reason,
        slots_count,
        suspended_players_count: suspended_count,
    })
}

/// Parse SMSG_LFG_JOIN_RESULT (opcode 0x2A1C).
///
/// Wire layout (TrinityCore `WorldPackets::LFG::LFGJoinResult::Write`):
///   RideTicket {
///     PackedGuid RequesterGuid,    // 2 mask bytes + variable data
///     uint32 Id,
///     uint32 Type,
///     int32  Time,
///     bit    Unknown925,           // followed by FlushBits → 1 byte
///   }
///   uint8  Result,
///   uint8  ResultDetail,
///   uint32 BlackList.size(),
///   uint32 BlackListNames.size(),
///   ...
pub fn parse_lfg_join_result(data: &[u8]) -> Option<LfgJoinResult> {
    let (mut pos, _guid_low, _guid_high) = parse_packed_guid(data)?;
    // RideTicket.Id, .Type, .Time, then a 1-bit Unknown925 padded to a full byte by FlushBits.
    if pos + 4 + 4 + 4 + 1 + 1 + 1 > data.len() {
        return None;
    }
    let queue_id = u32::from_le_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]);
    pos += 4;
    pos += 4; // RideType (uint32)
    let wait_time = u32::from_le_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]);
    pos += 4;
    pos += 1; // Unknown925 bit + FlushBits

    let result = data[pos];
    let result_detail = data[pos + 1];

    debug!(
        "Parsed SMSG_LFG_JOIN_RESULT: result={}, detail={}, queue_id={}, time={}",
        result, result_detail, queue_id, wait_time
    );

    Some(LfgJoinResult {
        result,
        result_detail,
        queue_id,
        wait_time,
        queue_length: 0,
    })
}

/// Parse SMSG_AUTH_RESPONSE (opcode 0x5AB6)
pub fn parse_auth_response(data: &[u8]) -> Option<AuthResponse> {
    if data.is_empty() {
        return None;
    }

    let result = data[0];
    let has_account_data = data.len() > 1;

    Some(AuthResponse {
        result,
        has_account_data,
    })
}

/// Get human-readable LFG result string
pub fn lfg_result_to_string(result: u8) -> &'static str {
    match result {
        0 => "OK",
        1 => "ROLE_CHECK_FAILED",
        2 => "GROUP_NOT_FULL",
        3 => "ALREADY_IN_GROUP",
        4 => "ALREADY_IN_LFG",
        5 => "INTERNAL_ERROR",
        _ => "UNKNOWN",
    }
}

/// Get human-readable LFG detail string
pub fn lfg_detail_to_string(detail: u8) -> &'static str {
    match detail {
        0 => "NONE",
        1 => "GROUP_TOO_SMALL",
        2 => "GROUP_TOO_LARGE",
        3 => "ROLE_CHECK_FAILED",
        4 => "INSUFFICIENT_EXPANSION",
        5 => "LEVEL_TOO_LOW",
        _ => "UNKNOWN",
    }
}

pub fn teleport_denied_to_string(reason: u8) -> &'static str {
    match reason {
        0 => "NONE",
        1 => "DEAD",
        2 => "FALLING",
        4 => "FATIGUE",
        6 => "NO_RETURN_LOCATION",
        _ => "UNKNOWN",
    }
}

#[cfg(test)]
mod tests;
