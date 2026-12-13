// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Server packet decoding into observed cast-lifecycle events.

use super::*;

pub(in crate::cast_lifecycle) fn decode_event(
    sequence: usize,
    connection: Connection,
    opcode: u16,
    payload: &[u8],
) -> ObservedEvent {
    let mut event = ObservedEvent {
        sequence,
        observation_sequence: 0,
        connection,
        connection_sequence: 0,
        opcode,
        kind: event_kind(opcode).to_string(),
        body_bytes: payload.len(),
        body_hex: hex::encode(payload),
        body_sha256: format!("{:x}", Sha256::digest(payload)),
        client_cast_id: None,
        server_cast_id: None,
        cast_id: None,
        caster: None,
        caster_unit: None,
        original_cast_id: None,
        spell_id: None,
        visual_id: None,
        cast_flags: None,
        cast_flags_ex: None,
        cast_time_ms: None,
        target: None,
        hit_targets: Vec::new(),
        miss_targets: Vec::new(),
        miss_statuses: Vec::new(),
        remaining_power: Vec::new(),
        remaining_runes: None,
        target_points: Vec::new(),
        ammo_display_id: None,
        ammo_inventory_type: None,
        full_combat_log: None,
        full_log_power_count: None,
        reason: None,
        failed_arg1: None,
        failed_arg2: None,
        error: None,
    };
    let parsed = match opcode {
        SMSG_SPELL_PREPARE => parse_prepare(payload, &mut event),
        SMSG_SPELL_START => parse_cast(payload, false, &mut event),
        SMSG_SPELL_GO => parse_cast(payload, true, &mut event),
        SMSG_CAST_FAILED => parse_cast_failed(payload, &mut event),
        SMSG_SPELL_FAILURE => parse_spell_failure(payload, &mut event, false),
        SMSG_SPELL_FAILED_OTHER => parse_spell_failure(payload, &mut event, true),
        SMSG_TIME_SYNC_REQUEST => parse_time_sync_request_sequence(payload).map(|_| ()),
        crate::loot_race::SMSG_LOOT_RESPONSE => {
            crate::loot_race::parse_loot_response(payload).map(|_| ())
        }
        crate::loot_race::SMSG_LOOT_MONEY_NOTIFY => parse_loot_money_notify(payload).map(|_| ()),
        crate::loot_race::SMSG_COIN_REMOVED => parse_loot_coin_removed(payload).map(|_| ()),
        SMSG_LOOT_RELEASE => parse_loot_release(payload).map(|_| ()),
        _ => Ok(()),
    };
    if let Err(error) = parsed {
        event.error = Some(error.to_string());
    }
    event
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::cast_lifecycle) struct LootMoneyNotifyFact {
    pub money: u64,
    pub money_mod: u64,
    pub sole_looter: bool,
}

pub(in crate::cast_lifecycle) fn parse_loot_money_notify(
    payload: &[u8],
) -> Result<LootMoneyNotifyFact> {
    if payload.len() != 17 {
        bail!("SMSG_LOOT_MONEY_NOTIFY must have a 17-byte body");
    }
    if payload[16] & 0x7F != 0 {
        bail!("SMSG_LOOT_MONEY_NOTIFY has nonzero padding bits");
    }
    Ok(LootMoneyNotifyFact {
        money: u64::from_le_bytes(payload[0..8].try_into()?),
        money_mod: u64::from_le_bytes(payload[8..16].try_into()?),
        sole_looter: payload[16] & 0x80 != 0,
    })
}

pub(in crate::cast_lifecycle) fn parse_loot_coin_removed(payload: &[u8]) -> Result<Guid> {
    let (used, low, high) =
        parse_packed_guid(payload).context("malformed SMSG_COIN_REMOVED GUID")?;
    if used != payload.len() {
        bail!("SMSG_COIN_REMOVED has unexpected trailing bytes");
    }
    Ok(Guid { low, high })
}

pub(in crate::cast_lifecycle) fn parse_loot_release(payload: &[u8]) -> Result<(Guid, Guid)> {
    let (loot_used, loot_low, loot_high) =
        parse_packed_guid(payload).context("malformed SMSG_LOOT_RELEASE loot GUID")?;
    let (owner_used, owner_low, owner_high) = parse_packed_guid(&payload[loot_used..])
        .context("malformed SMSG_LOOT_RELEASE owner GUID")?;
    if loot_used + owner_used != payload.len() {
        bail!("SMSG_LOOT_RELEASE has unexpected trailing bytes");
    }
    Ok((
        Guid {
            low: loot_low,
            high: loot_high,
        },
        Guid {
            low: owner_low,
            high: owner_high,
        },
    ))
}

fn event_kind(opcode: u16) -> &'static str {
    match opcode {
        SMSG_LOGIN_VERIFY_WORLD => "login_verify_world",
        SMSG_NEW_WORLD => "new_world",
        SMSG_TRANSFER_PENDING => "transfer_pending",
        SMSG_RESUME_TOKEN => "resume_token",
        SMSG_SUSPEND_TOKEN => "suspend_token",
        SMSG_MOVE_ROOT => "move_root",
        SMSG_MOVE_UNROOT => "move_unroot",
        SMSG_MOVE_SET_WATER_WALK => "move_water_walk",
        SMSG_MOVE_SET_LAND_WALK => "move_land_walk",
        SMSG_MOVE_SET_RUN_SPEED => "move_run_speed",
        SMSG_MOVE_SET_SWIM_SPEED => "move_swim_speed",
        SMSG_MOVE_TELEPORT => "move_teleport",
        SMSG_SPELL_PREPARE => "spell_prepare",
        SMSG_SPELL_START => "spell_start",
        SMSG_SPELL_GO => "spell_go",
        SMSG_CAST_FAILED => "cast_failed",
        SMSG_SPELL_FAILURE => "spell_failure",
        SMSG_SPELL_FAILED_OTHER => "spell_failed_other",
        SMSG_TIME_SYNC_REQUEST => "time_sync_request",
        crate::loot_race::SMSG_LOOT_RESPONSE => "loot_response",
        crate::loot_race::SMSG_LOOT_MONEY_NOTIFY => "loot_money_notify",
        crate::loot_race::SMSG_COIN_REMOVED => "coin_removed",
        SMSG_LOOT_RELEASE => "loot_release",
        _ => "other",
    }
}

fn parse_prepare(payload: &[u8], event: &mut ObservedEvent) -> Result<()> {
    let mut cursor = Cursor::new(payload);
    let client = cursor.guid()?;
    let server = cursor.guid()?;
    cursor.finish("SpellPrepare")?;
    event.client_cast_id = Some(client);
    event.server_cast_id = Some(server);
    event.cast_id = Some(server);
    Ok(())
}

fn parse_cast(payload: &[u8], is_go: bool, event: &mut ObservedEvent) -> Result<()> {
    let mut cursor = Cursor::new(payload);
    event.caster = Some(cursor.guid()?);
    event.caster_unit = Some(cursor.guid()?);
    let cast_id = cursor.guid()?;
    event.cast_id = Some(cast_id);
    event.server_cast_id = Some(cast_id);
    event.original_cast_id = Some(cursor.guid()?);
    event.spell_id = Some(cursor.i32()?);
    event.visual_id = Some(cursor.u32()?);
    event.cast_flags = Some(cursor.u32()?);
    event.cast_flags_ex = Some(cursor.u32()?);
    event.cast_time_ms = Some(cursor.u32()?);
    let _travel_time = cursor.u32()?;
    let _pitch = cursor.f32()?;
    let _destination_index = cursor.u8()?;
    let _immunity_school = cursor.u32()?;
    let _immunity_value = cursor.u32()?;
    let _prediction_points = cursor.u32()?;
    let _prediction_type = cursor.u8()?;
    let _prediction_beacon = cursor.guid()?;

    let counts = cursor.bytes(10)?;
    let hit_count = read_msb_bits(counts, 0, 16).context("invalid hit count")? as usize;
    let miss_count = read_msb_bits(counts, 16, 16).context("invalid miss count")? as usize;
    let miss_status_count =
        read_msb_bits(counts, 32, 16).context("invalid miss-status count")? as usize;
    let power_count =
        read_msb_bits(counts, 48, 9).context("invalid remaining-power count")? as usize;
    let has_runes = read_msb_bits(counts, 57, 1).context("invalid rune bit")? != 0;
    let target_point_count =
        read_msb_bits(counts, 58, 16).context("invalid target-point count")? as usize;
    let has_ammo_display = read_msb_bits(counts, 74, 1).context("invalid ammo-display bit")? != 0;
    let has_ammo_inventory =
        read_msb_bits(counts, 75, 1).context("invalid ammo-inventory bit")? != 0;
    if read_msb_bits(counts, 76, 4) != Some(0) {
        bail!("SpellCastData count padding is nonzero");
    }

    event.target = Some(parse_target(&mut cursor)?);
    for _ in 0..hit_count {
        event.hit_targets.push(cursor.guid()?);
    }
    for _ in 0..miss_count {
        event.miss_targets.push(cursor.guid()?);
    }
    for _ in 0..miss_status_count {
        let reason = cursor.u8()?;
        let reflect_status = (reason == 11).then(|| cursor.u8()).transpose()?;
        event.miss_statuses.push(MissStatusFact {
            reason,
            reflect_status,
        });
    }
    for _ in 0..power_count {
        event.remaining_power.push(PowerFact {
            amount: cursor.i32()?,
            power_type: cursor.i8()?,
        });
    }
    if has_runes {
        let start = cursor.u8()?;
        let count = cursor.u8()?;
        let cooldown_count = cursor.u32()? as usize;
        if cooldown_count > cursor.remaining() {
            bail!("RuneData cooldown count exceeds remaining packet bytes");
        }
        event.remaining_runes = Some(RuneFact {
            start,
            count,
            cooldowns: cursor.bytes(cooldown_count)?.to_vec(),
        });
    }
    for _ in 0..target_point_count {
        event.target_points.push(parse_target_point(&mut cursor)?);
    }
    if has_ammo_display {
        event.ammo_display_id = Some(cursor.i32()?);
    }
    if has_ammo_inventory {
        event.ammo_inventory_type = Some(cursor.i32()?);
    }
    if is_go {
        let full_log = cursor.u8()?;
        if full_log > 1 {
            bail!("invalid FullCombatLog bit {full_log}");
        }
        event.full_combat_log = Some(full_log != 0);
        if full_log != 0 {
            let _health = cursor.i64()?;
            let _attack_power = cursor.i32()?;
            let _spell_power = cursor.i32()?;
            let _armor = cursor.i32()?;
            let power_count = read_msb_bits(cursor.bytes(2)?, 0, 9)
                .context("invalid full-log power count")? as usize;
            event.full_log_power_count = Some(power_count);
            for _ in 0..power_count {
                let _power_type = cursor.i32()?;
                let _amount = cursor.i32()?;
                let _cost = cursor.i32()?;
            }
        }
    }
    cursor.finish(if is_go { "SpellGo" } else { "SpellStart" })
}

fn parse_cast_failed(payload: &[u8], event: &mut ObservedEvent) -> Result<()> {
    let mut cursor = Cursor::new(payload);
    let cast_id = cursor.guid()?;
    event.cast_id = Some(cast_id);
    event.spell_id = Some(cursor.i32()?);
    event.visual_id = Some(cursor.u32()?);
    event.reason = Some(cursor.i32()? as u32);
    event.failed_arg1 = Some(cursor.i32()?);
    event.failed_arg2 = Some(cursor.i32()?);
    cursor.finish("CastFailed")
}

fn parse_spell_failure(
    payload: &[u8],
    event: &mut ObservedEvent,
    failed_other: bool,
) -> Result<()> {
    let mut cursor = Cursor::new(payload);
    event.caster = Some(cursor.guid()?);
    let cast_id = cursor.guid()?;
    event.cast_id = Some(cast_id);
    event.spell_id = Some(cursor.i32()?);
    event.visual_id = Some(cursor.u32()?);
    event.reason = Some(if failed_other {
        cursor.u8()? as u32
    } else {
        cursor.u16()? as u32
    });
    cursor.finish(if failed_other {
        "SpellFailedOther"
    } else {
        "SpellFailure"
    })
}

fn parse_target(cursor: &mut Cursor<'_>) -> Result<TargetFact> {
    let header = cursor.bytes(5)?;
    let flags = read_msb_bits(header, 0, 28).context("invalid target flags")?;
    let has_src = read_msb_bits(header, 28, 1).context("invalid target src bit")? != 0;
    let has_dst = read_msb_bits(header, 29, 1).context("invalid target dst bit")? != 0;
    let has_orientation =
        read_msb_bits(header, 30, 1).context("invalid target orientation bit")? != 0;
    let has_map = read_msb_bits(header, 31, 1).context("invalid target map bit")? != 0;
    let name_length = read_msb_bits(header, 32, 7).context("invalid target name length")? as usize;
    let unit = cursor.guid()?;
    let item = cursor.guid()?;
    let src_location = has_src.then(|| parse_target_point(cursor)).transpose()?;
    let dst_location = has_dst.then(|| parse_target_point(cursor)).transpose()?;
    let orientation = has_orientation.then(|| cursor.f32()).transpose()?;
    let map_id = has_map.then(|| cursor.i32()).transpose()?;
    let name = String::from_utf8_lossy(cursor.bytes(name_length)?).into_owned();
    Ok(TargetFact {
        flags,
        unit,
        item,
        src_location,
        dst_location,
        orientation,
        map_id,
        name,
    })
}

fn parse_target_point(cursor: &mut Cursor<'_>) -> Result<TargetPointFact> {
    Ok(TargetPointFact {
        transport: cursor.guid()?,
        x: cursor.f32()?,
        y: cursor.f32()?,
        z: cursor.f32()?,
    })
}

pub(in crate::cast_lifecycle) struct Cursor<'a> {
    data: &'a [u8],
    position: usize,
}

impl<'a> Cursor<'a> {
    pub(in crate::cast_lifecycle) fn new(data: &'a [u8]) -> Self {
        Self { data, position: 0 }
    }

    pub(in crate::cast_lifecycle) fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.position)
    }

    pub(in crate::cast_lifecycle) fn bytes(&mut self, length: usize) -> Result<&'a [u8]> {
        let end = self
            .position
            .checked_add(length)
            .context("packet cursor overflow")?;
        let bytes = self
            .data
            .get(self.position..end)
            .context("truncated spell packet")?;
        self.position = end;
        Ok(bytes)
    }

    pub(in crate::cast_lifecycle) fn guid(&mut self) -> Result<Guid> {
        let (consumed, low, high) = parse_packed_guid(&self.data[self.position..])
            .context("truncated packed ObjectGuid")?;
        self.position = self
            .position
            .checked_add(consumed)
            .context("ObjectGuid cursor overflow")?;
        Ok(Guid { low, high })
    }

    pub(in crate::cast_lifecycle) fn u8(&mut self) -> Result<u8> {
        Ok(*self.bytes(1)?.first().unwrap())
    }

    fn i8(&mut self) -> Result<i8> {
        Ok(self.u8()? as i8)
    }

    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.bytes(2)?.try_into().unwrap()))
    }

    pub(in crate::cast_lifecycle) fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }

    pub(in crate::cast_lifecycle) fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }

    fn i64(&mut self) -> Result<i64> {
        Ok(i64::from_le_bytes(self.bytes(8)?.try_into().unwrap()))
    }

    pub(in crate::cast_lifecycle) fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }

    pub(in crate::cast_lifecycle) fn finish(&self, packet: &str) -> Result<()> {
        if self.position != self.data.len() {
            bail!(
                "{packet} has {} trailing byte(s)",
                self.data.len().saturating_sub(self.position)
            );
        }
        Ok(())
    }
}

pub(in crate::cast_lifecycle) fn read_msb_bits(
    data: &[u8],
    bit_offset: usize,
    bit_count: usize,
) -> Option<u32> {
    if bit_count > 32 || bit_offset.checked_add(bit_count)? > data.len().checked_mul(8)? {
        return None;
    }
    let mut value = 0u32;
    for bit in bit_offset..bit_offset + bit_count {
        value = (value << 1) | u32::from((data[bit / 8] >> (7 - bit % 8)) & 1);
    }
    Some(value)
}

pub(in crate::cast_lifecycle) fn write_msb_bits(
    data: &mut [u8],
    bit_offset: usize,
    bit_count: usize,
    value: u32,
) {
    for index in 0..bit_count {
        let source_bit = (value >> (bit_count - index - 1)) & 1;
        if source_bit != 0 {
            let destination = bit_offset + index;
            data[destination / 8] |= 1 << (7 - destination % 8);
        }
    }
}
