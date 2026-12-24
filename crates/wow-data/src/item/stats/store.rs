//! Store packets.
//!
//! Separated from item_stats.rs under #691.

use super::*;

/// In-memory store of item stat modifiers from ItemSparse.db2.
pub struct ItemStatsStore {
    stats: HashMap<u32, ItemStatEntry>,
    flags: HashMap<u32, [u32; 4]>,
    sparse_templates: HashMap<u32, ItemSparseTemplateEntry>,
    duration_in_inventory: HashMap<u32, u32>,
    gem_properties: HashMap<u32, u16>,
    socket_bonuses: HashMap<u32, u16>,
    page_ids: HashMap<u32, u16>,
    socket_templates: HashMap<u32, ItemSocketTemplateEntry>,
    random_property_templates: HashMap<u32, ItemRandomPropertyTemplateEntry>,
    weapon_templates: HashMap<u32, ItemWeaponTemplateEntry>,
    ranged_mod_ranges: HashMap<u32, f32>,
    food_types: HashMap<u32, u8>,
    table_hash_like_cpp: Option<u32>,
}

/// Known field byte sizes for ItemSparse.db2 (from field_meta).
///
/// ItemSparse has 73 fields (0-72). Fields 1-5 are inline strings.
/// The remaining fields have fixed byte sizes derived from the field_meta
/// "bits" value: byte_size = (32 - bits) / 8.
///
/// Returns (field_byte_size, is_string) for each field index.
fn field_layout() -> [(u8, bool); 73] {
    let mut layout = [(0u8, false); 73];

    // Field 0: _allowableRace (i64, 8 bytes)
    layout[0] = (8, false);

    // Fields 1-5: inline strings
    layout[1] = (0, true); // Description
    layout[2] = (0, true); // Display3
    layout[3] = (0, true); // Display2
    layout[4] = (0, true); // Display1
    layout[5] = (0, true); // Display

    // Fields 6-11: f32/i32 (4 bytes each)
    for i in 6..=11 {
        layout[i] = (4, false);
    }

    // Field 12: StatPercentageOfSocket[10] (10 × f32 = 40 bytes)
    layout[12] = (40, false);

    // Field 13: StatPercentEditor[10] (10 × i32 = 40 bytes)
    layout[13] = (40, false);

    // Fields 14-22: i32/u32/f32 (4 bytes each)
    for i in 14..=22 {
        layout[i] = (4, false);
    }

    // Field 23: Flags[4] (4 × i32 = 16 bytes)
    layout[23] = (16, false);

    // Fields 24-28: i32/u32 (4 bytes each)
    for i in 24..=28 {
        layout[i] = (4, false);
    }

    // Fields 29-36: u16 (2 bytes each)
    for i in 29..=36 {
        layout[i] = (2, false);
    }

    // Field 37: ZoneBound[2] (2 × u16 = 4 bytes)
    layout[37] = (4, false);

    // Fields 38-48: u16/i16 (2 bytes each)
    for i in 38..=48 {
        layout[i] = (2, false);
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
    for i in 54..=57 {
        layout[i] = (1, false);
    }

    // Field 58: SocketType[3] (3 × u8 = 3 bytes)
    layout[58] = (3, false);

    // Fields 59-64: u8/i8 (1 byte each)
    for i in 59..=64 {
        layout[i] = (1, false);
    }

    // Field 65: _statModifierBonusStat[10] (10 × i8 = 10 bytes)
    layout[65] = (10, false);

    // Fields 66-72: u8/i8 (1 byte each)
    for i in 66..=72 {
        layout[i] = (1, false);
    }

    layout
}

impl ItemStatsStore {
    pub fn from_parts(
        stats: impl IntoIterator<Item = (u32, ItemStatEntry)>,
        flags: impl IntoIterator<Item = (u32, [u32; 4])>,
    ) -> Self {
        Self {
            stats: stats.into_iter().collect(),
            flags: flags.into_iter().collect(),
            sparse_templates: HashMap::new(),
            duration_in_inventory: HashMap::new(),
            gem_properties: HashMap::new(),
            socket_bonuses: HashMap::new(),
            page_ids: HashMap::new(),
            socket_templates: HashMap::new(),
            random_property_templates: HashMap::new(),
            weapon_templates: HashMap::new(),
            ranged_mod_ranges: HashMap::new(),
            food_types: HashMap::new(),
            table_hash_like_cpp: None,
        }
    }

    pub fn from_sparse_templates(
        sparse_templates: impl IntoIterator<Item = (u32, ItemSparseTemplateEntry)>,
    ) -> Self {
        let sparse_templates: HashMap<_, _> = sparse_templates.into_iter().collect();
        let flags = sparse_templates
            .iter()
            .map(|(&id, template)| (id, template.flags))
            .collect();
        Self {
            stats: HashMap::new(),
            flags,
            sparse_templates,
            duration_in_inventory: HashMap::new(),
            gem_properties: HashMap::new(),
            socket_bonuses: HashMap::new(),
            page_ids: HashMap::new(),
            socket_templates: HashMap::new(),
            random_property_templates: HashMap::new(),
            weapon_templates: HashMap::new(),
            ranged_mod_ranges: HashMap::new(),
            food_types: HashMap::new(),
            table_hash_like_cpp: None,
        }
    }

    pub fn with_table_hash_like_cpp(mut self, table_hash: u32) -> Self {
        self.table_hash_like_cpp = Some(table_hash);
        self
    }

    pub fn table_hash_like_cpp(&self) -> Option<u32> {
        self.table_hash_like_cpp
    }

    /// Overlay C++ `hotfixes.item_sparse` `SellPrice` rows (official, then
    /// custom) and apply the final `hotfix_data` `RecordRemoved` pass
    /// (`DB2StorageBase::LoadFromDB` / `DB2StorageBase::EraseRecord`).
    pub fn apply_hotfix_sell_price_overlays_like_cpp(
        mut self,
        official_sell_prices: impl IntoIterator<Item = (u32, u32)>,
        custom_sell_prices: impl IntoIterator<Item = (u32, u32)>,
        removals: &crate::Db2HotfixRemovalStoreLikeCpp,
    ) -> Result<Self> {
        let table_hash = self
            .table_hash_like_cpp
            .context("ItemSparse.db2 is missing its WDC4 table hash")?;
        for (item_id, sell_price) in official_sell_prices {
            if let Some(template) = self.sparse_templates.get_mut(&item_id) {
                template.sell_price = sell_price;
            }
        }
        for (item_id, sell_price) in custom_sell_prices {
            if let Some(template) = self.sparse_templates.get_mut(&item_id) {
                template.sell_price = sell_price;
            }
        }
        for (removed_table_hash, record_id) in removals.removed_records_in_order_like_cpp() {
            if removed_table_hash != table_hash {
                continue;
            }
            let Ok(item_id) = u32::try_from(record_id) else {
                continue;
            };
            self.stats.remove(&item_id);
            self.flags.remove(&item_id);
            self.sparse_templates.remove(&item_id);
            self.duration_in_inventory.remove(&item_id);
            self.gem_properties.remove(&item_id);
            self.socket_bonuses.remove(&item_id);
            self.page_ids.remove(&item_id);
            self.socket_templates.remove(&item_id);
            self.random_property_templates.remove(&item_id);
            self.weapon_templates.remove(&item_id);
            self.ranged_mod_ranges.remove(&item_id);
            self.food_types.remove(&item_id);
        }
        Ok(self)
    }

    pub fn with_gem_properties(
        mut self,
        gem_properties: impl IntoIterator<Item = (u32, u16)>,
    ) -> Self {
        self.gem_properties = gem_properties.into_iter().collect();
        self
    }

    pub fn with_socket_bonuses(
        mut self,
        socket_bonuses: impl IntoIterator<Item = (u32, u16)>,
    ) -> Self {
        self.socket_bonuses = socket_bonuses.into_iter().collect();
        self
    }

    pub fn with_page_ids(mut self, page_ids: impl IntoIterator<Item = (u32, u16)>) -> Self {
        self.page_ids = page_ids.into_iter().collect();
        self
    }

    pub fn with_duration_in_inventory(
        mut self,
        durations: impl IntoIterator<Item = (u32, u32)>,
    ) -> Self {
        self.duration_in_inventory = durations.into_iter().collect();
        self
    }

    pub fn with_socket_templates(
        mut self,
        socket_templates: impl IntoIterator<Item = (u32, ItemSocketTemplateEntry)>,
    ) -> Self {
        self.socket_templates = socket_templates.into_iter().collect();
        self
    }

    pub fn from_random_property_templates(
        random_property_templates: impl IntoIterator<Item = (u32, ItemRandomPropertyTemplateEntry)>,
    ) -> Self {
        Self {
            stats: HashMap::new(),
            flags: HashMap::new(),
            sparse_templates: HashMap::new(),
            duration_in_inventory: HashMap::new(),
            gem_properties: HashMap::new(),
            socket_bonuses: HashMap::new(),
            page_ids: HashMap::new(),
            socket_templates: HashMap::new(),
            random_property_templates: random_property_templates.into_iter().collect(),
            weapon_templates: HashMap::new(),
            ranged_mod_ranges: HashMap::new(),
            food_types: HashMap::new(),
            table_hash_like_cpp: None,
        }
    }

    pub fn from_sparse_and_random_property_templates(
        sparse_templates: impl IntoIterator<Item = (u32, ItemSparseTemplateEntry)>,
        random_property_templates: impl IntoIterator<Item = (u32, ItemRandomPropertyTemplateEntry)>,
    ) -> Self {
        let sparse_templates: HashMap<_, _> = sparse_templates.into_iter().collect();
        let flags = sparse_templates
            .iter()
            .map(|(&id, template)| (id, template.flags))
            .collect();
        Self {
            stats: HashMap::new(),
            flags,
            sparse_templates,
            duration_in_inventory: HashMap::new(),
            gem_properties: HashMap::new(),
            socket_bonuses: HashMap::new(),
            page_ids: HashMap::new(),
            socket_templates: HashMap::new(),
            random_property_templates: random_property_templates.into_iter().collect(),
            weapon_templates: HashMap::new(),
            ranged_mod_ranges: HashMap::new(),
            food_types: HashMap::new(),
            table_hash_like_cpp: None,
        }
    }

    pub fn from_stats_sparse_and_random_property_templates(
        stats: impl IntoIterator<Item = (u32, ItemStatEntry)>,
        sparse_templates: impl IntoIterator<Item = (u32, ItemSparseTemplateEntry)>,
        random_property_templates: impl IntoIterator<Item = (u32, ItemRandomPropertyTemplateEntry)>,
    ) -> Self {
        let sparse_templates: HashMap<_, _> = sparse_templates.into_iter().collect();
        let flags = sparse_templates
            .iter()
            .map(|(&id, template)| (id, template.flags))
            .collect();
        Self {
            stats: stats.into_iter().collect(),
            flags,
            sparse_templates,
            duration_in_inventory: HashMap::new(),
            gem_properties: HashMap::new(),
            socket_bonuses: HashMap::new(),
            page_ids: HashMap::new(),
            socket_templates: HashMap::new(),
            random_property_templates: random_property_templates.into_iter().collect(),
            weapon_templates: HashMap::new(),
            ranged_mod_ranges: HashMap::new(),
            food_types: HashMap::new(),
            table_hash_like_cpp: None,
        }
    }

    pub fn from_weapon_templates(
        weapon_templates: impl IntoIterator<Item = (u32, ItemWeaponTemplateEntry)>,
    ) -> Self {
        Self {
            stats: HashMap::new(),
            flags: HashMap::new(),
            sparse_templates: HashMap::new(),
            duration_in_inventory: HashMap::new(),
            gem_properties: HashMap::new(),
            socket_bonuses: HashMap::new(),
            page_ids: HashMap::new(),
            socket_templates: HashMap::new(),
            random_property_templates: HashMap::new(),
            weapon_templates: weapon_templates.into_iter().collect(),
            ranged_mod_ranges: HashMap::new(),
            food_types: HashMap::new(),
            table_hash_like_cpp: None,
        }
    }

    /// Load item stat modifiers from ItemSparse.db2.
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        let path = Path::new(data_dir)
            .join("dbc")
            .join(locale)
            .join("ItemSparse.db2");

        let reader = Wdc4Reader::open(&path)
            .with_context(|| format!("failed to open {}", path.display()))?;

        let layout = field_layout();
        let mut stats = HashMap::new();
        let mut flags = HashMap::with_capacity(reader.total_count());
        let mut sparse_templates = HashMap::with_capacity(reader.total_count());
        let mut duration_in_inventory = HashMap::with_capacity(reader.total_count());
        let mut gem_properties = HashMap::with_capacity(reader.total_count());
        let mut socket_bonuses = HashMap::with_capacity(reader.total_count());
        let mut page_ids = HashMap::with_capacity(reader.total_count());
        let mut socket_templates = HashMap::with_capacity(reader.total_count());
        let mut random_property_templates = HashMap::with_capacity(reader.total_count());
        let mut weapon_templates = HashMap::with_capacity(reader.total_count());
        let mut ranged_mod_ranges = HashMap::new();
        let mut loaded = 0u32;

        for (id, idx) in reader.iter_records() {
            // Get raw record bytes
            let record_bytes = reader.record_bytes(idx);
            if record_bytes.is_none() {
                continue;
            }
            let record = record_bytes.unwrap();

            // Read fields sequentially, tracking position
            let mut pos = 0usize;

            // Field offsets for the stat fields we care about
            let mut dmg_variance_offset: usize = 0;
            let mut duration_in_inventory_offset: usize = 0;
            let mut bag_family_offset: usize = 0;
            let mut start_quest_id_offset: usize = 0;
            let mut item_range_offset: usize = 0;
            let mut stackable_offset: usize = 0;
            let mut max_count_offset: usize = 0;
            let mut lock_id_offset: usize = 0;
            let mut required_reputation_rank_offset: usize = 0;
            let mut sell_price_offset: usize = 0;
            let mut buy_price_offset: usize = 0;
            let mut vendor_stack_count_offset: usize = 0;
            let mut price_variance_offset: usize = 0;
            let mut price_random_value_offset: usize = 0;
            let mut flags_offset: usize = 0;
            let mut other_faction_item_id_offset: usize = 0;
            let mut content_tuning_id_offset: usize = 0;
            let mut player_level_to_item_level_curve_id_offset: usize = 0;
            let mut max_durability_offset: usize = 0;
            let mut limit_category_offset: usize = 0;
            let mut gem_properties_offset: usize = 0;
            let mut socket_bonus_offset: usize = 0;
            let mut page_id_offset: usize = 0;
            let mut required_skill_rank_offset: usize = 0;
            let mut required_skill_offset: usize = 0;
            let mut socket_types_offset: usize = 0;
            let mut instance_bound_offset: usize = 0;
            let mut zone_bound_offset: usize = 0;
            let mut required_reputation_faction_offset: usize = 0;
            let mut allowable_class_offset: usize = 0;
            let mut item_delay_offset: usize = 0;
            let mut min_damage_offset: usize = 0;
            let mut max_damage_offset: usize = 0;
            let mut resistances_offset: usize = 0;
            let mut stat_amount_offset: usize = 0;
            let mut item_level_offset: usize = 0;
            let mut expansion_id_offset: usize = 0;
            let mut bonding_offset: usize = 0;
            let mut damage_damage_type_offset: usize = 0;
            let mut stat_type_offset: usize = 0;
            let mut container_slots_offset: usize = 0;
            let mut inventory_type_offset: usize = 0;
            let mut quality_offset: usize = 0;

            for (fi, &(byte_size, is_string)) in layout.iter().enumerate() {
                if fi == 6 {
                    dmg_variance_offset = pos;
                }
                if fi == 7 {
                    duration_in_inventory_offset = pos;
                }
                if fi == 9 {
                    bag_family_offset = pos;
                }
                if fi == 10 {
                    start_quest_id_offset = pos;
                }
                if fi == 11 {
                    item_range_offset = pos;
                }
                if fi == 14 {
                    stackable_offset = pos;
                }
                if fi == 15 {
                    max_count_offset = pos;
                }
                if fi == 39 {
                    lock_id_offset = pos;
                }
                if fi == 16 {
                    required_reputation_rank_offset = pos;
                }
                if fi == 18 {
                    sell_price_offset = pos;
                }
                if fi == 19 {
                    buy_price_offset = pos;
                }
                if fi == 20 {
                    vendor_stack_count_offset = pos;
                }
                if fi == 21 {
                    price_variance_offset = pos;
                }
                if fi == 22 {
                    price_random_value_offset = pos;
                }
                if fi == 23 {
                    flags_offset = pos;
                }
                if fi == 24 {
                    other_faction_item_id_offset = pos;
                }
                if fi == 26 {
                    content_tuning_id_offset = pos;
                }
                if fi == 27 {
                    player_level_to_item_level_curve_id_offset = pos;
                }
                if fi == 28 {
                    max_durability_offset = pos;
                }
                if fi == 32 {
                    limit_category_offset = pos;
                }
                if fi == 33 {
                    gem_properties_offset = pos;
                }
                if fi == 34 {
                    socket_bonus_offset = pos;
                }
                if fi == 40 {
                    page_id_offset = pos;
                }
                if fi == 43 {
                    required_skill_rank_offset = pos;
                }
                if fi == 44 {
                    required_skill_offset = pos;
                }
                if fi == 36 {
                    instance_bound_offset = pos;
                }
                if fi == 37 {
                    zone_bound_offset = pos;
                }
                if fi == 42 {
                    required_reputation_faction_offset = pos;
                }
                // C++ ItemSparseMeta field 46 is AllowableClass; fields 47-48
                // are ItemRandomSuffixGroupID and RandomSelect.
                if fi == 46 {
                    allowable_class_offset = pos;
                }
                if fi == 41 {
                    item_delay_offset = pos;
                }
                if fi == 45 {
                    item_level_offset = pos;
                }
                if fi == 49 {
                    min_damage_offset = pos;
                }
                if fi == 50 {
                    max_damage_offset = pos;
                }
                if fi == 51 {
                    resistances_offset = pos;
                }
                if fi == 53 {
                    stat_amount_offset = pos;
                }
                if fi == 54 {
                    expansion_id_offset = pos;
                }
                if fi == 58 {
                    socket_types_offset = pos;
                }
                if fi == 63 {
                    bonding_offset = pos;
                }
                if fi == 64 {
                    damage_damage_type_offset = pos;
                }
                if fi == 65 {
                    stat_type_offset = pos;
                }
                if fi == 66 {
                    container_slots_offset = pos;
                }
                if fi == 69 {
                    inventory_type_offset = pos;
                }
                if fi == 70 {
                    quality_offset = pos;
                }

                if is_string {
                    // Scan past inline null-terminated string
                    while pos < record.len() && record[pos] != 0 {
                        pos += 1;
                    }
                    if pos < record.len() {
                        pos += 1; // skip null terminator
                    }
                } else {
                    pos += byte_size as usize;
                }
            }

            // Extract stat data from the computed offsets
            if stat_amount_offset + 20 > record.len() || stat_type_offset + 10 > record.len() {
                continue;
            }

            if duration_in_inventory_offset + 4 <= record.len() {
                duration_in_inventory.insert(id, read_u32(record, duration_in_inventory_offset));
            }

            let mut raw_flags = [0u32; 4];
            if flags_offset + 16 <= record.len() {
                for (flag_index, flag) in raw_flags.iter_mut().enumerate() {
                    let offset = flags_offset + flag_index * 4;
                    *flag = u32::from_le_bytes([
                        record[offset],
                        record[offset + 1],
                        record[offset + 2],
                        record[offset + 3],
                    ]);
                }
                flags.insert(id, raw_flags);
            }

            if bag_family_offset + 4 <= record.len()
                && start_quest_id_offset + 4 <= record.len()
                && stackable_offset + 4 <= record.len()
                && max_count_offset + 4 <= record.len()
                && lock_id_offset + 2 <= record.len()
                && required_reputation_rank_offset + 4 <= record.len()
                && sell_price_offset + 4 <= record.len()
                && buy_price_offset + 4 <= record.len()
                && vendor_stack_count_offset + 4 <= record.len()
                && price_variance_offset + 4 <= record.len()
                && price_random_value_offset + 4 <= record.len()
                && flags_offset + 16 <= record.len()
                && other_faction_item_id_offset + 4 <= record.len()
                && content_tuning_id_offset + 4 <= record.len()
                && player_level_to_item_level_curve_id_offset + 4 <= record.len()
                && max_durability_offset + 4 <= record.len()
                && limit_category_offset + 2 <= record.len()
                && gem_properties_offset + 2 <= record.len()
                && instance_bound_offset + 2 <= record.len()
                && zone_bound_offset + 4 <= record.len()
                && required_reputation_faction_offset + 2 <= record.len()
                && allowable_class_offset + 2 <= record.len()
                && expansion_id_offset < record.len()
                && bonding_offset < record.len()
                && container_slots_offset < record.len()
                && inventory_type_offset < record.len()
            {
                sparse_templates.insert(
                    id,
                    ItemSparseTemplateEntry {
                        flags: raw_flags,
                        bag_family: read_u32(record, bag_family_offset),
                        start_quest_id: read_i32(record, start_quest_id_offset),
                        stackable: read_i32(record, stackable_offset),
                        max_count: read_i32(record, max_count_offset),
                        lock_id: read_u16(record, lock_id_offset),
                        required_reputation_rank: read_i32(record, required_reputation_rank_offset),
                        sell_price: read_u32(record, sell_price_offset),
                        buy_price: read_u32(record, buy_price_offset),
                        vendor_stack_count: read_u32(record, vendor_stack_count_offset),
                        price_variance: read_f32(record, price_variance_offset),
                        price_random_value: read_f32(record, price_random_value_offset),
                        other_faction_item_id: read_i32(record, other_faction_item_id_offset),
                        content_tuning_id: read_i32(record, content_tuning_id_offset),
                        player_level_to_item_level_curve_id: read_i32(
                            record,
                            player_level_to_item_level_curve_id_offset,
                        ),
                        max_durability: read_u32(record, max_durability_offset),
                        limit_category: read_u16(record, limit_category_offset),
                        instance_bound: read_u16(record, instance_bound_offset),
                        zone_bound: [
                            read_u16(record, zone_bound_offset),
                            read_u16(record, zone_bound_offset + 2),
                        ],
                        required_reputation_faction: read_u16(
                            record,
                            required_reputation_faction_offset,
                        ),
                        allowable_class: read_i16(record, allowable_class_offset),
                        required_expansion: record[expansion_id_offset],
                        bonding: record[bonding_offset],
                        container_slots: record[container_slots_offset],
                        inventory_type: record[inventory_type_offset] as i8,
                    },
                );
                gem_properties.insert(id, read_u16(record, gem_properties_offset));
                if socket_bonus_offset + 2 <= record.len() {
                    let bonus = read_u16(record, socket_bonus_offset);
                    if bonus != 0 {
                        socket_bonuses.insert(id, bonus);
                    }
                }
                if page_id_offset + 2 <= record.len() {
                    let page_id = read_u16(record, page_id_offset);
                    if page_id != 0 {
                        page_ids.insert(id, page_id);
                    }
                }
                if required_skill_rank_offset + 2 <= record.len()
                    && required_skill_offset + 2 <= record.len()
                    && socket_types_offset + 3 <= record.len()
                {
                    socket_templates.insert(
                        id,
                        ItemSocketTemplateEntry {
                            socket_types: [
                                record[socket_types_offset],
                                record[socket_types_offset + 1],
                                record[socket_types_offset + 2],
                            ],
                            required_skill_id: read_u16(record, required_skill_offset),
                            required_skill_rank: read_u16(record, required_skill_rank_offset),
                        },
                    );
                }
            }

            if item_level_offset + 2 <= record.len()
                && inventory_type_offset < record.len()
                && quality_offset < record.len()
            {
                random_property_templates.insert(
                    id,
                    ItemRandomPropertyTemplateEntry {
                        item_level: read_u16(record, item_level_offset),
                        quality: record[quality_offset] as i8,
                        inventory_type: record[inventory_type_offset] as i8,
                    },
                );
            }

            if dmg_variance_offset + 4 <= record.len()
                && item_delay_offset + 2 <= record.len()
                && min_damage_offset + 10 <= record.len()
                && max_damage_offset + 10 <= record.len()
                && damage_damage_type_offset < record.len()
            {
                let mut min_damage = [0u16; 5];
                let mut max_damage = [0u16; 5];
                for i in 0..5 {
                    min_damage[i] = read_u16(record, min_damage_offset + i * 2);
                    max_damage[i] = read_u16(record, max_damage_offset + i * 2);
                }
                weapon_templates.insert(
                    id,
                    ItemWeaponTemplateEntry {
                        dmg_variance: read_f32(record, dmg_variance_offset),
                        item_delay: read_u16(record, item_delay_offset),
                        min_damage,
                        max_damage,
                        damage_damage_type: record[damage_damage_type_offset],
                    },
                );
            }
            if item_range_offset + 4 <= record.len() {
                let item_range = read_f32(record, item_range_offset);
                if item_range > 0.0 {
                    ranged_mod_ranges.insert(id, item_range);
                }
            }

            // Extract C++ ItemSparseEntry::Resistances[7] (field 51).
            let mut resistances = [0i16; 7];
            if resistances_offset + 14 <= record.len() {
                for (school, resistance) in resistances.iter_mut().enumerate() {
                    let offset = resistances_offset + school * 2;
                    *resistance = i16::from_le_bytes([record[offset], record[offset + 1]]);
                }
            }
            let item_armor = i32::from(resistances[0]);

            let mut entry = ItemStatEntry {
                stats: [(-1i8, 0i16); 10],
                resistances,
                armor: item_armor,
            };

            let mut has_any = item_armor > 0;
            for i in 0..10 {
                let stat_type = record[stat_type_offset + i] as i8;
                let amount_off = stat_amount_offset + i * 2;
                let stat_amount = i16::from_le_bytes([record[amount_off], record[amount_off + 1]]);
                entry.stats[i] = (stat_type, stat_amount);
                if stat_type != -1 && stat_type != 0 && stat_amount != 0 {
                    has_any = true;
                } else if stat_type == 0 && stat_amount != 0 {
                    // stat_type=0 (Mana) with non-zero amount is valid
                    has_any = true;
                }
            }

            if has_any {
                stats.insert(id, entry);
                loaded += 1;
            }
        }

        info!(
            "Loaded {} items with stat modifiers from {}",
            loaded,
            path.display()
        );
        Ok(Self {
            stats,
            flags,
            sparse_templates,
            duration_in_inventory,
            gem_properties,
            socket_bonuses,
            page_ids,
            socket_templates,
            random_property_templates,
            weapon_templates,
            ranged_mod_ranges,
            food_types: HashMap::new(),
            table_hash_like_cpp: Some(reader.table_hash()),
        })
    }

    /// Look up stat modifiers for an item.
    pub fn get(&self, item_id: u32) -> Option<&ItemStatEntry> {
        self.stats.get(&item_id)
    }

    /// C++ `ItemTemplate::GetGemProperties` (`ItemSparseEntry::GemProperties`).
    pub fn gem_properties(&self, item_id: u32) -> Option<u16> {
        self.gem_properties.get(&item_id).copied()
    }

    /// C++ `ItemTemplate::GetSocketBonus` (`ItemSparseEntry::SocketMatchEnchantmentId`, field 34).
    pub fn socket_bonus(&self, item_id: u32) -> Option<u16> {
        self.socket_bonuses.get(&item_id).copied()
    }

    /// C++ `ItemTemplate::GetPageText` (`ItemSparseEntry::PageID`, field 40).
    pub fn page_id(&self, item_id: u32) -> Option<u16> {
        self.page_ids.get(&item_id).copied()
    }

    pub fn socket_template(&self, item_id: u32) -> Option<&ItemSocketTemplateEntry> {
        self.socket_templates.get(&item_id)
    }

    /// Return C++ `ItemSparseEntry::Flags[0..4]` for an item.
    pub fn raw_flags(&self, item_id: u32) -> Option<[u32; 4]> {
        self.flags.get(&item_id).copied()
    }

    /// Return C++ `ItemSparseEntry::Flags[0]` as `ItemFlags`.
    pub fn item_flags(&self, item_id: u32) -> Option<ItemFlags> {
        self.raw_flags(item_id)
            .map(|flags| ItemFlags::from_bits_retain(u64::from(flags[0])))
    }

    /// Return the C++ `ItemSparseEntry` subset needed by `ItemTemplate` helpers.
    pub fn sparse_template(&self, item_id: u32) -> Option<&ItemSparseTemplateEntry> {
        self.sparse_templates.get(&item_id)
    }

    /// C++ `ItemTemplate::GetDuration` (`ItemSparseEntry::DurationInInventory`).
    pub fn duration_in_inventory(&self, item_id: u32) -> Option<u32> {
        self.duration_in_inventory.get(&item_id).copied()
    }

    /// Iterate over the represented C++ `_itemTemplateStore` extended-data subset.
    pub fn sparse_templates_like_cpp(
        &self,
    ) -> impl Iterator<Item = (u32, &ItemSparseTemplateEntry)> {
        self.sparse_templates
            .iter()
            .map(|(&item_id, template)| (item_id, template))
    }

    /// Return the C++ `ItemSparseEntry` subset used by random-property generation.
    pub fn random_property_template(
        &self,
        item_id: u32,
    ) -> Option<&ItemRandomPropertyTemplateEntry> {
        self.random_property_templates.get(&item_id)
    }

    /// Return the C++ `ItemSparseEntry` weapon subset used by `_ApplyWeaponDamage`.
    pub fn weapon_template(&self, item_id: u32) -> Option<&ItemWeaponTemplateEntry> {
        self.weapon_templates.get(&item_id)
    }

    /// C++ `ItemTemplate::GetRangedModRange()` (`ItemSparseEntry::ItemRange`, field 11).
    pub fn ranged_mod_range_like_cpp(&self, item_id: u32) -> Option<f32> {
        self.ranged_mod_ranges.get(&item_id).copied()
    }

    /// Insert a synthetic `ItemRange` percentage (`100.0` = 1.0x) for tests.
    pub fn with_ranged_mod_ranges_like_cpp(
        mut self,
        ranges: impl IntoIterator<Item = (u32, f32)>,
    ) -> Self {
        self.ranged_mod_ranges = ranges.into_iter().collect();
        self
    }

    /// C++ `ItemTemplate::FoodType` (`world.item_template_addon.FoodType`, `Pet.cpp:1099`).
    pub fn food_type_like_cpp(&self, item_id: u32) -> u8 {
        self.food_types.get(&item_id).copied().unwrap_or(0)
    }

    /// Populate C++ `item_template_addon.FoodType` mappings (`1=Meat..8=RawFish`).
    pub fn with_food_types_like_cpp(mut self, types: impl IntoIterator<Item = (u32, u8)>) -> Self {
        self.food_types = types.into_iter().collect();
        self
    }

    /// Number of items with stats.
    pub fn len(&self) -> usize {
        self.stats.len()
    }

    /// Whether the store is empty.
    pub fn is_empty(&self) -> bool {
        self.stats.is_empty()
    }

    /// Install or clear the process-wide live [`ItemStatsStore`] for read-only
    /// consumers (such as `SMSG_INSPECT_RESULT` average item level).
    pub fn install_global_live_store_like_cpp(store: Option<std::sync::Arc<Self>>) {
        if let Ok(mut guard) = GLOBAL_LIVE_ITEM_STATS_STORE.write() {
            *guard = store;
        }
    }

    /// Read the process-wide live [`ItemStatsStore`], if installed.
    #[must_use]
    pub fn global_live_store_like_cpp() -> Option<std::sync::Arc<Self>> {
        GLOBAL_LIVE_ITEM_STATS_STORE
            .read()
            .ok()
            .and_then(|guard| guard.clone())
    }
}

static GLOBAL_LIVE_ITEM_STATS_STORE: std::sync::RwLock<Option<std::sync::Arc<ItemStatsStore>>> =
    std::sync::RwLock::new(None);

fn read_u32(record: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        record[offset],
        record[offset + 1],
        record[offset + 2],
        record[offset + 3],
    ])
}

fn read_i32(record: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes([
        record[offset],
        record[offset + 1],
        record[offset + 2],
        record[offset + 3],
    ])
}

fn read_f32(record: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes([
        record[offset],
        record[offset + 1],
        record[offset + 2],
        record[offset + 3],
    ])
}

fn read_u16(record: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([record[offset], record[offset + 1]])
}

fn read_i16(record: &[u8], offset: usize) -> i16 {
    i16::from_le_bytes([record[offset], record[offset + 1]])
}

#[test]
fn item_sparse_item_level_uses_cpp_field_45_like_cpp() {
    let data_dir = "/home/server/woltk-server-core/Data";
    let locale = "enUS";
    let path = std::path::Path::new(data_dir)
        .join("dbc")
        .join(locale)
        .join("ItemSparse.db2");
    if !path.exists() {
        eprintln!("Skipping test: ItemSparse.db2 not found");
        return;
    }

    let store = ItemStatsStore::load(data_dir, locale).expect("failed to load ItemStatsStore");

    for (item_id, expected_min_level) in [
        (47692, 200),
        (40681, 200),
        (40450, 200),
        (34528, 150),
        (41928, 150),
    ] {
        let template = store
            .random_property_template(item_id)
            .unwrap_or_else(|| panic!("missing ItemSparse random-property template {item_id}"));
        assert!(
            template.item_level >= expected_min_level,
            "item {item_id} should read C++ ItemSparse field 45 as item level, got {}",
            template.item_level
        );
    }
}

#[cfg(test)]
#[path = "tests/sparse_load.rs"]
mod sparse_load;
