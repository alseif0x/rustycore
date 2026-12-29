//! Field byte layout and little-endian readers for `ItemSparse.db2`.

/// Known field byte sizes for `ItemSparse.db2` (from `field_meta`).
///
/// `ItemSparse` has 73 fields (`0..=72`). Fields `1..=5` are inline
/// null-terminated strings (`Description`, `Display3`, `Display2`, `Display1`,
/// `Display`). The remaining fields have fixed byte sizes derived from the
/// `field_meta` `"bits"` value: `byte_size = (32 - bits) / 8`.
///
/// Returns `(field_byte_size, is_string)` for each field index.
pub(super) fn field_layout() -> [(u8, bool); 73] {
    let mut layout = [(0u8, false); 73];

    // Field 0: AllowableRace (i64, 8 bytes)
    layout[0] = (8, false);

    // Fields 1-5: inline strings
    layout[1] = (0, true); // Description
    layout[2] = (0, true); // Display3
    layout[3] = (0, true); // Display2
    layout[4] = (0, true); // Display1
    layout[5] = (0, true); // Display

    // Fields 6-11: f32/i32 (4 bytes each)
    for item in &mut layout[6..=11] {
        *item = (4, false);
    }

    // Field 12: StatPercentageOfSocket[10] (10 × f32 = 40 bytes)
    layout[12] = (40, false);

    // Field 13: StatPercentEditor[10] (10 × i32 = 40 bytes)
    layout[13] = (40, false);

    // Fields 14-22: i32/u32/f32 (4 bytes each)
    for item in &mut layout[14..=22] {
        *item = (4, false);
    }

    // Field 23: Flags[4] (4 × i32 = 16 bytes)
    layout[23] = (16, false);

    // Fields 24-28: i32/u32 (4 bytes each)
    for item in &mut layout[24..=28] {
        *item = (4, false);
    }

    // Fields 29-36: u16 (2 bytes each)
    for item in &mut layout[29..=36] {
        *item = (2, false);
    }

    // Field 37: ZoneBound[2] (2 × u16 = 4 bytes)
    layout[37] = (4, false);

    // Fields 38-48: u16/i16 (2 bytes each)
    for item in &mut layout[38..=48] {
        *item = (2, false);
    }

    // Field 49: MinDamage[5] (5 × u16 = 10 bytes)
    layout[49] = (10, false);

    // Field 50: MaxDamage[5] (5 × u16 = 10 bytes)
    layout[50] = (10, false);

    // Field 51: Resistances[7] (7 × i16 = 14 bytes)
    layout[51] = (14, false);

    // Field 52: ScalingStatDistributionID (u16, 2 bytes)
    layout[52] = (2, false);

    // Field 53: StatModifierBonusAmount[10] (10 × i16 = 20 bytes)
    layout[53] = (20, false);

    // Fields 54-57: u8/i8 (1 byte each)
    for item in &mut layout[54..=57] {
        *item = (1, false);
    }

    // Field 58: SocketType[3] (3 × u8 = 3 bytes)
    layout[58] = (3, false);

    // Fields 59-64: u8/i8 (1 byte each)
    for item in &mut layout[59..=64] {
        *item = (1, false);
    }

    // Field 65: StatModifierBonusStat[10] (10 × i8 = 10 bytes)
    layout[65] = (10, false);

    // Fields 66-72: u8/i8 (1 byte each)
    for item in &mut layout[66..=72] {
        *item = (1, false);
    }

    layout
}

pub(super) fn read_i64(record: &[u8], offset: usize) -> i64 {
    i64::from_le_bytes([
        record[offset],
        record[offset + 1],
        record[offset + 2],
        record[offset + 3],
        record[offset + 4],
        record[offset + 5],
        record[offset + 6],
        record[offset + 7],
    ])
}

pub(super) fn read_u32(record: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        record[offset],
        record[offset + 1],
        record[offset + 2],
        record[offset + 3],
    ])
}

pub(super) fn read_i32(record: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes([
        record[offset],
        record[offset + 1],
        record[offset + 2],
        record[offset + 3],
    ])
}

pub(super) fn read_f32(record: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes([
        record[offset],
        record[offset + 1],
        record[offset + 2],
        record[offset + 3],
    ])
}

pub(super) fn read_u16(record: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([record[offset], record[offset + 1]])
}

pub(super) fn read_i16(record: &[u8], offset: usize) -> i16 {
    i16::from_le_bytes([record[offset], record[offset + 1]])
}
