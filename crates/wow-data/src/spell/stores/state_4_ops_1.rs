//! Spell metadata loading and exact field operations.
//!
//! Indexed effect hydration and reads live in the sibling effects module.

use super::*;

mod db2_loaders;

fn spell_misc_rows_in_record_id_order(
    store: &crate::spell_db2::SpellMiscStore,
) -> Vec<&crate::spell_db2::SpellMiscEntry> {
    let mut rows = store.entries_like_cpp().collect::<Vec<_>>();
    rows.sort_unstable_by_key(|misc| misc.id);
    rows
}

impl SpellStore {
    /// Create a new empty spell store.
    pub fn new() -> Self {
        Self {
            spells: HashMap::new(),
            spell_info_keys_like_cpp: crate::spell_info_keys::SpellInfoKeyStoreLikeCpp::default(),
            regular_visual_override_targets: BTreeSet::new(),
            spell_effects_by_difficulty: HashMap::new(),
            spell_effect_item_types_like_cpp: HashMap::new(),
            spell_effect_radius_index_2_like_cpp: HashMap::new(),
            spell_effect_chain_amplitude_like_cpp: HashMap::new(),
            spell_effect_bonus_coefficient_like_cpp: HashMap::new(),
            spell_effect_points_per_resource_like_cpp: HashMap::new(),
            spell_effect_resource_coefficient_like_cpp: HashMap::new(),
            spell_misc_attributes: HashMap::new(),
            spell_misc_attributes_by_difficulty: HashMap::new(),
            spell_interrupt_flags: HashMap::new(),
            spell_cast_interrupt_flags: HashMap::new(),
            spell_interrupt_rows_by_id: BTreeMap::new(),
            spell_hit_categories_by_difficulty: HashMap::new(),
            spell_categories_loaded: false,
            spell_misc_loaded: false,
            spell_hit_misc_by_difficulty: HashMap::new(),
            spell_hit_effect_mechanics_by_difficulty: HashMap::new(),
            spell_shapeshift_masks: HashMap::new(),
            implicit_target_conditions: HashMap::new(),
            cast_costs_like_cpp: None,
            cast_times_by_difficulty_like_cpp: HashMap::new(),
            cast_time_payload_loaded_like_cpp: false,
            cooldowns_by_difficulty_like_cpp: HashMap::new(),
            cooldown_payload_loaded_like_cpp: false,
            power_costs_by_difficulty_like_cpp: HashMap::new(),
            power_cost_payload_loaded_like_cpp: false,
            spell_focus_requirements_like_cpp: HashMap::new(),
            spell_facing_caster_flags_like_cpp: HashMap::new(),
            spell_required_areas_id_like_cpp: HashMap::new(),
            keybound_overrides_like_cpp: HashMap::new(),
            npc_mana_cost_scaler_like_cpp: BTreeMap::new(),
            spell_names_like_cpp: HashMap::new(),
        }
    }

    /// Insert a spell name entry (`SpellName.db2`: `ID -> Name`).
    pub fn insert_spell_name_like_cpp(&mut self, spell_id: u32, name: impl Into<String>) {
        self.spell_names_like_cpp.insert(spell_id, name.into());
    }

    /// Borrow all known spell names (`ID -> Name`) loaded from `SpellName.db2`.
    #[must_use]
    pub fn spell_names_like_cpp(&self) -> &HashMap<u32, String> {
        &self.spell_names_like_cpp
    }

    /// Insert a `SpellKeyboundOverride.db2` row (`override_id -> spell_id`).
    pub fn insert_keybound_override_like_cpp(&mut self, override_id: u32, spell_id: i32) {
        self.keybound_overrides_like_cpp
            .insert(override_id, spell_id);
    }

    /// Look up the target spell ID for `CMSG_KEYBOUND_OVERRIDE` (`SpellHandler.cpp:564`).
    pub fn keybound_override_spell_id_like_cpp(&self, override_id: u32) -> Option<i32> {
        self.keybound_overrides_like_cpp.get(&override_id).copied()
    }

    /// Insert a 1-based row into `sNpcManaCostScalerGameTable` (`gt/NPCManaCostScaler.txt`).
    pub fn insert_npc_mana_cost_scaler_like_cpp(&mut self, level: u32, scaler: f32) {
        if level > 0 && scaler.is_finite() {
            self.npc_mana_cost_scaler_like_cpp.insert(level, scaler);
        }
    }

    /// Parse `gt/NPCManaCostScaler.txt` (`Level\tScalar` with CRLF/LF endings,
    /// `GameTables.cpp:46-95, 127`) and populate `npc_mana_cost_scaler_like_cpp`.
    pub fn load_npc_mana_cost_scaler_str_like_cpp(&mut self, contents: &str) -> usize {
        let mut loaded = 0_usize;
        for line in contents.lines().skip(1) {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let mut cols = trimmed.split_whitespace();
            if let (Some(level_str), Some(scaler_str)) = (cols.next(), cols.next())
                && let (Ok(level), Ok(scaler)) =
                    (level_str.parse::<u32>(), scaler_str.parse::<f32>())
                && level > 0
                && scaler.is_finite()
            {
                self.npc_mana_cost_scaler_like_cpp.insert(level, scaler);
                loaded += 1;
            }
        }
        loaded
    }

    /// Whether `sNpcManaCostScalerGameTable` has been populated on this `SpellStore`.
    #[must_use]
    pub fn has_npc_mana_cost_scaler_like_cpp(&self) -> bool {
        !self.npc_mana_cost_scaler_like_cpp.is_empty()
    }

    /// Look up `sNpcManaCostScalerGameTable.GetRow(level)` (`GameTables.h:230-236`):
    /// returns `None` when `level == 0` or outside the loaded table.
    #[must_use]
    pub fn npc_mana_cost_scaler_like_cpp(&self, level: u32) -> Option<f32> {
        self.npc_mana_cost_scaler_like_cpp.get(&level).copied()
    }
    pub(super) fn make_pair64_like_cpp(low: i32, high: i32) -> u64 {
        u64::from(low as u32) | (u64::from(high as u32) << 32)
    }
    /// Resolve the fields consumed by C++ spell-hit logic through the
    /// requested difficulty and its `FallbackDifficultyID` chain.
    ///
    /// `SpellCategories`, `SpellMisc`, and every `SpellEffect` slot fall back
    /// independently. This matters when a difficulty overrides only one of
    /// those contributors.
    pub fn hit_metadata_for_difficulty_like_cpp(
        &self,
        spell_id: i32,
        requested_difficulty_id: u8,
        difficulty_store: Option<&crate::difficulty::DifficultyStore>,
    ) -> Option<SpellHitMetadataLikeCpp> {
        let mut metadata = SpellHitMetadataLikeCpp::default();
        let mut has_metadata = false;
        let mut categories_resolved = false;
        let mut misc_resolved = false;
        let mut difficulty_id = requested_difficulty_id;
        let mut visited = [false; 256];

        loop {
            let visited_slot = &mut visited[usize::from(difficulty_id)];
            if *visited_slot {
                break;
            }
            *visited_slot = true;

            if !categories_resolved
                && let Some(categories) = self
                    .spell_hit_categories_by_difficulty
                    .get(&(spell_id, difficulty_id))
            {
                metadata.category_id = categories.category_id;
                metadata.charge_category_id = categories.charge_category_id;
                metadata.defense_type = categories.defense_type;
                metadata.spell_mechanic = categories.spell_mechanic;
                categories_resolved = true;
                has_metadata = true;
            }
            if !misc_resolved
                && let Some(misc) = self
                    .spell_hit_misc_by_difficulty
                    .get(&(spell_id, difficulty_id))
            {
                metadata.school_mask = misc.school_mask;
                misc_resolved = true;
                has_metadata = true;
            }
            if let Some(effect_mechanics) = self
                .spell_hit_effect_mechanics_by_difficulty
                .get(&(spell_id, difficulty_id))
            {
                has_metadata = true;
                for (&effect_index, effect) in effect_mechanics {
                    metadata
                        .effect_mechanics
                        .entry(effect_index)
                        .or_insert(effect.mechanic);
                }
            }

            if difficulty_id == 0 {
                break;
            }
            difficulty_id = difficulty_store
                .and_then(|store| store.get(u32::from(difficulty_id)))
                .map_or(0, |difficulty| difficulty.fallback_difficulty_id);
        }

        has_metadata.then_some(metadata)
    }

    /// Resolve C++ `SpellInfo::DmgClass` (`SpellCategories.DefenseType`, `SpellInfo.cpp:1248`)
    /// through `requested_difficulty_id` and its `FallbackDifficultyID` chain.
    ///
    /// Returns `None` when no `SpellCategories` row exists for the spell (distinct from
    /// `Some(0)` = `SPELL_DAMAGE_CLASS_NONE`).
    pub fn spell_dmg_class_for_difficulty_like_cpp(
        &self,
        spell_id: i32,
        requested_difficulty_id: u8,
        difficulty_store: Option<&crate::difficulty::DifficultyStore>,
    ) -> Option<i8> {
        let mut difficulty_id = requested_difficulty_id;
        let mut visited = [false; 256];
        loop {
            let visited_slot = &mut visited[usize::from(difficulty_id)];
            if *visited_slot {
                return None;
            }
            *visited_slot = true;
            if let Some(categories) = self
                .spell_hit_categories_by_difficulty
                .get(&(spell_id, difficulty_id))
            {
                return Some(categories.defense_type);
            }
            if difficulty_id == 0 {
                return None;
            }
            difficulty_id = difficulty_store
                .and_then(|store| store.get(u32::from(difficulty_id)))
                .map_or(0, |difficulty| difficulty.fallback_difficulty_id);
        }
    }

    /// Resolve C++ `SpellInfo::GetAllEffectsMechanicMask()` (`SpellInfo.cpp:2441-2452`)
    /// through `requested_difficulty_id` and its `FallbackDifficultyID` chain: the bitwise
    /// union of `1u64 << Mechanic` (spell-level) and `1u64 << effect.Mechanic` for every
    /// non-zero effect mechanic in `1..64`.
    pub fn spell_all_effects_mechanic_mask_for_difficulty_like_cpp(
        &self,
        spell_id: i32,
        requested_difficulty_id: u8,
        difficulty_store: Option<&crate::difficulty::DifficultyStore>,
    ) -> u64 {
        let Some(metadata) = self.hit_metadata_for_difficulty_like_cpp(
            spell_id,
            requested_difficulty_id,
            difficulty_store,
        ) else {
            return 0;
        };
        let mut mask = 0_u64;
        let spell_mech = i32::from(metadata.spell_mechanic);
        if (1..64).contains(&spell_mech) {
            mask |= 1_u64 << spell_mech;
        }
        for &eff_mech in metadata.effect_mechanics.values() {
            if (1..64).contains(&eff_mech) {
                mask |= 1_u64 << eff_mech;
            }
        }
        mask
    }
    /// Read only the `SpellCategories` mechanic row at the exact difficulty.
    ///
    /// `Some(0)` is an explicit category row and differs from no row. Callers
    /// that need source-difficulty inheritance must resolve it separately.
    pub fn spell_mechanic_for_exact_difficulty(
        &self,
        spell_id: i32,
        difficulty_id: u8,
    ) -> Option<i8> {
        self.spell_hit_categories_by_difficulty
            .get(&(spell_id, difficulty_id))
            .map(|categories| categories.spell_mechanic)
    }

    /// Read the effective spell category at the selected `SpellInfo` key's
    /// difficulty. A loaded category catalog with no row means category zero;
    /// an unhydrated catalog remains unknown.
    pub fn category_id_at_difficulty(
        &self,
        spell_id: u32,
        requested_difficulty_id: u8,
        difficulties: Option<&crate::difficulty::DifficultyStore>,
    ) -> Result<u32, SpellCategoryReadError> {
        if !self.spell_categories_loaded {
            return Err(SpellCategoryReadError::MetadataUnavailable);
        }

        let spell_key = spell_id as i32;
        let has_any_row = self
            .spell_hit_categories_by_difficulty
            .keys()
            .any(|(candidate_id, _)| *candidate_id == spell_key);
        let category_id = crate::spell::resolve_spell_catalog_value(
            requested_difficulty_id,
            difficulties,
            has_any_row,
            |difficulty_id| {
                self.spell_hit_categories_by_difficulty
                    .get(&(spell_key, difficulty_id))
                    .map(|row| row.category_id)
            },
        )
        .map_err(SpellCategoryReadError::Catalog)?;

        Ok(category_id.unwrap_or(0))
    }

    /// Resolve C++ `SpellInfo::StartRecoveryCategory` from the selected
    /// SpellCategories family through the map difficulty fallback chain.
    pub fn start_recovery_category_at_difficulty_like_cpp(
        &self,
        spell_id: u32,
        requested_difficulty_id: u8,
        difficulties: Option<&crate::difficulty::DifficultyStore>,
    ) -> Result<u32, SpellCategoryReadError> {
        if !self.spell_categories_loaded {
            return Err(SpellCategoryReadError::MetadataUnavailable);
        }

        let spell_key = spell_id as i32;
        let has_any_row = self
            .spell_hit_categories_by_difficulty
            .keys()
            .any(|(candidate_id, _)| *candidate_id == spell_key);
        let category_id = crate::spell::resolve_spell_catalog_value(
            requested_difficulty_id,
            difficulties,
            has_any_row,
            |difficulty_id| {
                self.spell_hit_categories_by_difficulty
                    .get(&(spell_key, difficulty_id))
                    .map(|row| row.start_recovery_category_id)
            },
        )
        .map_err(SpellCategoryReadError::Catalog)?;

        Ok(category_id.unwrap_or(0))
    }

    pub fn charge_category_id_at_difficulty_like_cpp(
        &self,
        spell_id: u32,
        requested_difficulty_id: u8,
        difficulties: Option<&crate::difficulty::DifficultyStore>,
    ) -> Result<u32, SpellCategoryReadError> {
        if !self.spell_categories_loaded {
            return Err(SpellCategoryReadError::MetadataUnavailable);
        }

        let spell_key = spell_id as i32;
        let has_any_row = self
            .spell_hit_categories_by_difficulty
            .keys()
            .any(|(candidate_id, _)| *candidate_id == spell_key);
        let charge_category_id = crate::spell::resolve_spell_catalog_value(
            requested_difficulty_id,
            difficulties,
            has_any_row,
            |difficulty_id| {
                self.spell_hit_categories_by_difficulty
                    .get(&(spell_key, difficulty_id))
                    .map(|row| row.charge_category_id)
            },
        )
        .map_err(SpellCategoryReadError::Catalog)?;

        Ok(charge_category_id.unwrap_or(0))
    }

    /// Resolve C++ `SpellInfo::PreventionType` from effective SpellCategories
    /// rows through the selected difficulty's fallback chain.
    pub fn prevention_type_at_difficulty_like_cpp(
        &self,
        spell_id: u32,
        requested_difficulty_id: u8,
        difficulties: Option<&crate::difficulty::DifficultyStore>,
    ) -> Result<u32, SpellCategoryReadError> {
        if !self.spell_categories_loaded {
            return Err(SpellCategoryReadError::MetadataUnavailable);
        }
        let spell_key = spell_id as i32;
        let has_any_row = self
            .spell_hit_categories_by_difficulty
            .keys()
            .any(|(candidate_id, _)| *candidate_id == spell_key);
        let prevention_type = crate::spell::resolve_spell_catalog_value(
            requested_difficulty_id,
            difficulties,
            has_any_row,
            |difficulty_id| {
                self.spell_hit_categories_by_difficulty
                    .get(&(spell_key, difficulty_id))
                    .map(|row| row.prevention_type)
            },
        )
        .map_err(SpellCategoryReadError::Catalog)?;
        Ok(prevention_type.unwrap_or(0))
    }

    pub(in crate::spell) fn empty_spell_info_like_cpp(spell_id: i32) -> SpellInfo {
        SpellInfo {
            spell_id,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: 0,
            effect_base_points: 0,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: Vec::new(),
        }
    }
    /// Load the exact regular `SpellInfo` key authority that still has
    /// non-core Hotfix DB2 contributors outside #509.
    pub fn load_spell_info_key_seed_from_hotfix_rows_like_cpp(
        data_dir: &str,
        locale: &str,
        spell_name_store: &crate::spell_db2::SpellNameStore,
        hotfix_removals: &crate::Db2HotfixRemovalStoreLikeCpp,
        hotfix_overlays: crate::SpellInfoKeyHotfixOverlaysLikeCpp,
    ) -> Result<Self> {
        let spell_info_keys_like_cpp =
            crate::spell_info_keys::SpellInfoKeyStoreLikeCpp::load_from_hotfix_rows_like_cpp(
                data_dir,
                locale,
                spell_name_store,
                hotfix_removals,
                hotfix_overlays,
            )?;
        let mut store = Self::new();
        store.spell_info_keys_like_cpp = spell_info_keys_like_cpp;
        for entry in spell_name_store.entries_like_cpp() {
            store
                .spell_names_like_cpp
                .insert(entry.id, entry.name.clone());
        }
        if let Ok(kb) = crate::spell_db2::SpellKeyboundOverrideStore::load(data_dir, locale) {
            for entry in kb.entries_like_cpp() {
                store
                    .keybound_overrides_like_cpp
                    .insert(entry.id, entry.data);
            }
        }
        let gt_path = std::path::Path::new(data_dir)
            .join("gt")
            .join("NPCManaCostScaler.txt");
        if let Ok(contents) = std::fs::read_to_string(&gt_path) {
            store.load_npc_mana_cost_scaler_str_like_cpp(&contents);
        }
        Ok(store)
    }
    /// Hydrate the represented `SpellInfo` payload from already-effective DB2
    /// authorities while preserving C++ `SpellMgr::LoadSpellInfoStore` order.
    pub fn hydrate_effective_core_db2_like_cpp(
        self,
        stores: EffectiveCoreSpellDb2StoresLikeCpp,
    ) -> Self {
        let mut store = Self::from_spell_db2_stores_like_cpp(
            &stores.spell_categories,
            &stores.spell_misc,
            &stores.spell_effect,
            &stores.spell_shapeshift,
        );
        store.spell_info_keys_like_cpp = self.spell_info_keys_like_cpp;
        store.keybound_overrides_like_cpp = self.keybound_overrides_like_cpp;
        store.npc_mana_cost_scaler_like_cpp = self.npc_mana_cost_scaler_like_cpp;
        store.spell_names_like_cpp = self.spell_names_like_cpp;
        store.apply_db2_interrupts_like_cpp(&stores.spell_interrupts);
        store.apply_db2_cast_times_like_cpp(&stores.spell_misc, &stores.spell_cast_times);
        store.apply_db2_cooldowns_like_cpp(&stores.spell_cooldowns);
        store.apply_db2_casting_requirements_like_cpp(&stores.spell_casting_requirements);
        store.apply_db2_power_costs_like_cpp(&stores.spell_power, &stores.spell_power_difficulty);
        store.apply_interrupt_flag_corrections_like_cpp();

        info!(
            "Loaded {} spells from SpellMisc/SpellEffect DB2 with hotfix overlay",
            store.spells.len()
        );
        store
    }
    /// Whether C++ `SpellMgr::GetSpellInfo` has an exact regular-spell key.
    ///
    /// This is deliberately separate from [`Self::get`]. `get` exposes the
    /// subset of `SpellInfo` payload fields Rust currently hydrates, whereas
    /// C++ creates existence keys from twenty DB2 contributors.
    pub fn contains_spell_info_exact_like_cpp(&self, spell_id: u32, difficulty_id: u8) -> bool {
        self.spell_info_keys_like_cpp
            .contains_exact_like_cpp(spell_id, difficulty_id)
    }
    /// Build the represented payload for the exact selected C++ SpellInfo key.
    /// The exact key check remains independent from the partially hydrated
    /// difficulty-zero `SpellInfo` map.
    pub fn spell_info_for_exact_key_like_cpp(
        &self,
        spell_id: i32,
        difficulty_id: u8,
        difficulty_store: Option<&crate::difficulty::DifficultyStore>,
    ) -> Result<Option<SpellInfo>, crate::spell::SpellInfoPayloadResolutionErrorLikeCpp> {
        let spell_key = spell_id as u32;
        if !self.contains_spell_info_exact_like_cpp(spell_key, difficulty_id) {
            return Ok(None);
        }
        let mut info = Self::empty_spell_info_like_cpp(spell_id);
        info.cast_time_ms =
            self.resolve_cast_time_payload_like_cpp(spell_id, difficulty_id, difficulty_store)?;
        let (cooldown, recovery, category_recovery) =
            self.resolve_cooldown_payload_like_cpp(spell_id, difficulty_id, difficulty_store)?;
        info.cooldown_ms = cooldown;
        info.recovery_time_ms = recovery.max(category_recovery);
        info.power_costs =
            self.resolve_power_cost_payload_like_cpp(spell_id, difficulty_id, difficulty_store)?;
        if let Some(required_focus) = self.spell_focus_requirements_like_cpp.get(&spell_id) {
            info.requires_spell_focus = *required_focus;
        }
        info.effects = crate::spell::resolve_spell_effect_rows(
            self,
            spell_id,
            difficulty_id,
            difficulty_store,
        )
        .map_err(crate::spell::SpellInfoPayloadResolutionErrorLikeCpp::EffectRows)?
        .into_iter()
        .cloned()
        .collect();
        Self::hydrate_primary_effect(&mut info);
        Ok(Some(info))
    }

    pub fn spell_info_for_difficulty_like_cpp(
        &self,
        spell_id: i32,
        requested_difficulty_id: u8,
        difficulty_store: Option<&crate::difficulty::DifficultyStore>,
    ) -> Result<Option<(SpellInfo, u8)>, crate::spell::SpellInfoPayloadResolutionErrorLikeCpp> {
        let Some(actual_difficulty_id) = crate::spell::resolve_spell_info_key_difficulty(
            self,
            spell_id as u32,
            requested_difficulty_id,
            difficulty_store,
        )
        .map_err(crate::spell::SpellInfoPayloadResolutionErrorLikeCpp::Catalog)?
        else {
            return Ok(None);
        };
        self.spell_info_for_exact_key_like_cpp(spell_id, actual_difficulty_id, difficulty_store)
            .map(|info| info.map(|info| (info, actual_difficulty_id)))
    }
    /// Exact regular `SpellInfo` keys in deterministic `(SpellID, Difficulty)` order.
    pub fn spell_info_keys_in_order_like_cpp(&self) -> Vec<(u32, u8)> {
        self.spell_info_keys_like_cpp.exact_keys_in_order_like_cpp()
    }
    /// Whether C++ `GetSpellInfo(id, DIFFICULTY_NONE)` would find a regular
    /// or server-side spell.
    ///
    /// The shipped DB2 has no difficulty-zero row, but C++ permits SQL
    /// overlays to add one and then follows its `FallbackDifficultyID` chain.
    /// Keep that behavior for loader foreign-key checks while stopping an
    /// invalid custom cycle instead of hanging startup forever.
    pub fn contains_spell_info_difficulty_none_like_cpp(
        &self,
        serverside_spells: &ServersideSpellStoreLikeCpp,
        difficulty_store: &crate::difficulty::DifficultyStore,
        spell_id: u32,
    ) -> bool {
        let mut difficulty_id = 0u8;
        let mut visited = HashSet::new();
        loop {
            if !visited.insert(difficulty_id) {
                return false;
            }
            if self.contains_spell_info_exact_like_cpp(spell_id, difficulty_id)
                || serverside_spells
                    .get_serverside_spell_like_cpp(spell_id, u32::from(difficulty_id))
                    .is_some()
            {
                return true;
            }
            let Some(difficulty) = difficulty_store.get(u32::from(difficulty_id)) else {
                return false;
            };
            difficulty_id = difficulty.fallback_difficulty_id;
        }
    }
    /// Whether C++ `_GetSpellInfo(id)` would find any regular difficulty.
    pub fn contains_spell_info_any_difficulty_like_cpp(&self, spell_id: u32) -> bool {
        self.spell_info_keys_like_cpp
            .contains_any_difficulty_like_cpp(spell_id)
    }
    pub fn spell_info_key_count_like_cpp(&self) -> usize {
        self.spell_info_keys_like_cpp.len()
    }
    pub(super) fn apply_db2_hit_metadata_like_cpp(
        &mut self,
        spell_categories_store: &crate::spell_db2::SpellCategoriesStore,
        spell_misc_store: &crate::spell_db2::SpellMiscStore,
        spell_effect_store: &crate::spell_db2::SpellEffectDb2Store,
    ) {
        for categories in spell_categories_store.entries_like_cpp() {
            // C++ carries this relationship as uint32. Retain its full-width
            // bit pattern in the signed Rust key used by the hit index.
            let spell_id = categories.spell_id as i32;
            let row = SpellHitCategoriesRowLikeCpp {
                record_id: categories.id,
                // C++ assigns the signed DB2 fields directly into the
                // corresponding uint32 SpellInfo members.
                category_id: categories.category as u32,
                start_recovery_category_id: categories.start_recovery_category as u32,
                charge_category_id: categories.charge_category as u32,
                prevention_type: categories.prevention_type as u32,
                defense_type: categories.defense_type,
                spell_mechanic: categories.mechanic,
                dispel_type: categories.dispel_type,
            };
            self.spell_hit_categories_by_difficulty
                .entry((spell_id, categories.difficulty_id))
                .and_modify(|current| {
                    if row.record_id > current.record_id {
                        *current = row;
                    }
                })
                .or_insert(row);
        }
        self.spell_categories_loaded = true;

        for misc in spell_misc_store.entries_like_cpp() {
            let Ok(spell_id) = i32::try_from(misc.spell_id) else {
                continue;
            };
            let row = SpellHitMiscRowLikeCpp {
                record_id: misc.id,
                school_mask: misc.school_mask,
                range_index: misc.range_index,
                duration_index: misc.duration_index,
                speed: misc.speed,
                launch_delay: misc.launch_delay,
            };
            self.spell_hit_misc_by_difficulty
                .entry((spell_id, misc.difficulty_id))
                .and_modify(|current| {
                    if row.record_id > current.record_id {
                        *current = row;
                    }
                })
                .or_insert(row);
        }
        self.spell_misc_loaded = true;

        for effect in spell_effect_store.entries_like_cpp() {
            let Ok(spell_id) = i32::try_from(effect.spell_id) else {
                continue;
            };
            let difficulty_id = effect.difficulty_id as u8;
            let Ok(effect_index) = u32::try_from(effect.effect_index) else {
                continue;
            };
            if effect_index >= MAX_SPELL_EFFECTS_LIKE_CPP as u32 {
                continue;
            }
            let row = SpellHitEffectMechanicRowLikeCpp {
                record_id: effect.id,
                mechanic: effect.effect_mechanic,
                aura_period: effect.effect_aura_period,
            };
            self.spell_hit_effect_mechanics_by_difficulty
                .entry((spell_id, difficulty_id))
                .or_default()
                .entry(effect_index)
                .and_modify(|current| {
                    if row.record_id > current.record_id {
                        *current = row;
                    }
                })
                .or_insert(row);
        }
    }
    pub(in crate::spell) fn from_spell_db2_stores_like_cpp(
        spell_categories_store: &crate::spell_db2::SpellCategoriesStore,
        spell_misc_store: &crate::spell_db2::SpellMiscStore,
        spell_effect_store: &crate::spell_db2::SpellEffectDb2Store,
        spell_shapeshift_store: &crate::spell_db2::SpellShapeshiftStore,
    ) -> Self {
        let mut store = Self::new();

        store.apply_db2_hit_metadata_like_cpp(
            spell_categories_store,
            spell_misc_store,
            spell_effect_store,
        );

        for misc in spell_misc_rows_in_record_id_order(spell_misc_store) {
            let spell_id = misc.spell_id as i32;
            let difficulty_id = misc.difficulty_id;
            let attributes = misc.attributes.map(|attribute| attribute as u32);
            store
                .spell_misc_attributes_by_difficulty
                .insert((spell_id, difficulty_id), attributes);
            if difficulty_id != 0 {
                continue;
            }
            store
                .spells
                .entry(spell_id)
                .or_insert_with(|| Self::empty_spell_info_like_cpp(spell_id));
            store.spell_misc_attributes.insert(spell_id, attributes);
        }

        store.hydrate_spell_effect_rows(spell_effect_store);

        for shapeshift in spell_shapeshift_store.entries_like_cpp() {
            if shapeshift.spell_id <= 0 {
                continue;
            }
            store.spell_shapeshift_masks.insert(
                shapeshift.spell_id,
                (
                    Self::make_pair64_like_cpp(
                        shapeshift.shapeshift_mask[0],
                        shapeshift.shapeshift_mask[1],
                    ),
                    Self::make_pair64_like_cpp(
                        shapeshift.shapeshift_exclude[0],
                        shapeshift.shapeshift_exclude[1],
                    ),
                ),
            );
        }

        store
    }
    /// C++ `SpellMgr::LoadSpellInfoStore` copies the difficulty-specific
    /// `SpellInterrupts` row into `SpellInfo`. The current Rust `SpellInfo`
    /// keeps related DB2 joins in `SpellStore`, so retain both interrupt masks
    /// here without widening every dynamically constructed test SpellInfo.
    pub(in crate::spell) fn apply_db2_interrupts_like_cpp(
        &mut self,
        spell_interrupts_store: &crate::spell_db2::SpellInterruptsStore,
    ) {
        for interrupts in spell_interrupts_store.entries_like_cpp() {
            self.store_signed_interrupt_row_with_cast_flags_by_id_like_cpp(
                interrupts.id,
                interrupts.spell_id,
                interrupts.difficulty_id,
                u32::from(interrupts.interrupt_flags as u16),
                interrupts.aura_interrupt_flags,
                interrupts.channel_interrupt_flags,
            );
        }
        self.rebuild_interrupt_flags_from_rows_like_cpp();
    }
    /// Apply one file/hotfix `SpellInterrupts` row. DB2 stores the bit fields
    /// as signed integers, while C++ preserves their complete `uint32` bit
    /// pattern in `SpellInfo`.
    #[cfg(test)]
    pub(in crate::spell) fn store_signed_interrupt_row_by_id_like_cpp(
        &mut self,
        row_id: u32,
        spell_id: u32,
        difficulty_id: u8,
        aura_interrupt_flags: [i32; 2],
        channel_interrupt_flags: [i32; 2],
    ) -> bool {
        self.store_signed_interrupt_row_with_cast_flags_by_id_like_cpp(
            row_id,
            spell_id,
            difficulty_id,
            0,
            aura_interrupt_flags,
            channel_interrupt_flags,
        )
    }
    pub(in crate::spell) fn store_signed_interrupt_row_with_cast_flags_by_id_like_cpp(
        &mut self,
        row_id: u32,
        spell_id: u32,
        difficulty_id: u8,
        cast_interrupt_flags: u32,
        aura_interrupt_flags: [i32; 2],
        channel_interrupt_flags: [i32; 2],
    ) -> bool {
        let Ok(spell_id) = i32::try_from(spell_id) else {
            return false;
        };
        self.spell_interrupt_rows_by_id.insert(
            row_id,
            SpellInterruptRowLikeCpp {
                key: (spell_id, difficulty_id),
                cast_interrupt_flags,
                flags: (
                    aura_interrupt_flags.map(|flag| flag as u32),
                    channel_interrupt_flags.map(|flag| flag as u32),
                ),
            },
        );
        true
    }
    /// Rebuild the relational lookup once per load phase. C++ DB2 storage is
    /// indexed and iterated by ascending record ID, so later IDs win if two
    /// records resolve to the same spell/difficulty key.
    pub(in crate::spell) fn rebuild_interrupt_flags_from_rows_like_cpp(&mut self) {
        self.spell_interrupt_flags.clear();
        self.spell_cast_interrupt_flags.clear();
        for row in self.spell_interrupt_rows_by_id.values() {
            self.spell_interrupt_flags.insert(row.key, row.flags);
            self.spell_cast_interrupt_flags
                .insert(row.key, row.cast_interrupt_flags);
        }
    }
    /// Import world-DB `serverside_spell` interrupt masks into the same
    /// effective lookup used by live aura/channel decisions. C++ inserts these
    /// SpellInfo rows before applying corrections; effective file plus SQL
    /// `SpellName` IDs were already rejected while the server-side store was
    /// built.
    pub fn apply_serverside_spell_interrupts_like_cpp(
        &mut self,
        serverside_spells: &ServersideSpellStoreLikeCpp,
    ) {
        for info in serverside_spells
            .spell_infos_by_spell_and_difficulty
            .values()
        {
            let Ok(spell_id) = i32::try_from(info.row.spell_id) else {
                continue;
            };
            self.insert_spell_interrupt_flags_for_difficulty_like_cpp(
                spell_id,
                info.row.difficulty_id as u8,
                info.row.aura_interrupt_flags,
                info.row.channel_interrupt_flags,
            );
            self.spell_cast_interrupt_flags.insert(
                (spell_id, info.row.difficulty_id as u8),
                info.row.interrupt_flags,
            );
        }
        self.apply_interrupt_flag_corrections_like_cpp();
    }
    /// Interrupt-mask subset of C++ `SpellMgr::LoadSpellInfoCorrections`.
    /// `ApplySpellFix` mutates every difficulty variant, so update every stored
    /// key for each affected spell after DB2/hotfix/server-side composition.
    pub(in crate::spell) fn apply_interrupt_flag_corrections_like_cpp(&mut self) {
        const HOSTILE_ACTION_RECEIVED: u32 = 0x0000_0001;
        const DAMAGE: u32 = 0x0000_0002;
        const ACTION: u32 = 0x0000_0004;
        const MOVING: u32 = 0x0000_0008;
        const ANIM: u32 = 0x0000_0020;
        const LEAVE_WORLD: u32 = 0x0008_0000;

        for spell_id in [61_719, 29_726, 63_414, 24_314, 99_252] {
            if self.spells.contains_key(&spell_id)
                && !self
                    .spell_interrupt_flags
                    .keys()
                    .any(|(known_spell_id, _)| *known_spell_id == spell_id)
            {
                self.spell_interrupt_flags
                    .insert((spell_id, 0), ([0; 2], [0; 2]));
            }
        }

        for ((spell_id, _), (aura, channel)) in &mut self.spell_interrupt_flags {
            match *spell_id {
                // Easter Lay Noblegarden Egg Aura.
                61_719 => aura[0] = HOSTILE_ACTION_RECEIVED | DAMAGE,
                // Test Ribbon Pole Channel.
                29_726 => channel[0] &= !ACTION,
                // Spinning Up (Mimiron).
                63_414 => *channel = [0; 2],
                // Threatening Gaze.
                24_314 => aura[0] |= ACTION | MOVING | ANIM,
                // Blaze of Glory.
                99_252 => aura[0] |= LEAVE_WORLD,
                _ => {}
            }
        }
    }
}
