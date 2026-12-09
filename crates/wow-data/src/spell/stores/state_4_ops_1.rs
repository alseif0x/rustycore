//! Spell metadata loading and exact field operations.
//!
//! Indexed effect hydration and reads live in the sibling effects module.

use super::*;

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
        }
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
    /// [M0.1/#14] Apply DB2 cast times onto already-built SpellInfo rows.
    ///
    /// Mirrors the C++ SpellInfo ctor `CastTimeEntry =
    /// sSpellCastTimesStore.LookupEntry(_misc->CastingTimeIndex)` (SpellInfo.cpp:1185)
    /// + `CalcCastTime`: cast time = `max(Base, Minimum)`, clamped to ≥ 0
    /// (SpellInfo.cpp:3922). Must run AFTER the hotfix merge, which overwrites
    /// `cast_time_ms` (and would clobber this back to 0).
    pub(in crate::spell) fn apply_db2_cast_times_like_cpp(
        &mut self,
        spell_misc_store: &crate::spell_db2::SpellMiscStore,
        spell_cast_times_store: &crate::spell_db2::SpellCastTimesStore,
    ) {
        self.cast_time_payload_loaded_like_cpp = true;
        for misc in spell_misc_store.entries_like_cpp() {
            let spell_id = misc.spell_id as i32;
            let cast_time = spell_cast_times_store
                .get(u32::from(misc.casting_time_index))
                .map(|entry| entry.base.max(entry.minimum).max(0) as u32);
            self.cast_times_by_difficulty_like_cpp.insert(
                (spell_id, misc.difficulty_id),
                (misc.casting_time_index, cast_time),
            );
            if misc.difficulty_id == 0
                && let Some(spell) = self.spells.get_mut(&spell_id)
                && let Some(cast_time) = cast_time
            {
                spell.cast_time_ms = cast_time;
            }
        }
    }
    /// [M0.1/#14] Apply DB2 per-spell cooldowns onto already-built SpellInfo rows.
    ///
    /// Mirrors C++ SpellInfo `RecoveryTime/CategoryRecoveryTime` from
    /// `sSpellCooldownsStore` (SpellInfo.cpp:1263) and `GetRecoveryTime() =
    /// max(RecoveryTime, CategoryRecoveryTime)` (SpellInfo.cpp:3981) — the per-spell
    /// cooldown the cast gate checks (`recovery_time_ms`). `StartRecoveryTime` (the
    /// GCD) is a separate mechanic and is intentionally left to the GCD path.
    /// Must run AFTER the hotfix merge (which overwrites `recovery_time_ms`).
    pub(in crate::spell) fn apply_db2_cooldowns_like_cpp(
        &mut self,
        spell_cooldowns_store: &crate::spell_db2::SpellCooldownsStore,
    ) {
        self.cooldown_payload_loaded_like_cpp = true;
        for entry in spell_cooldowns_store.entries_like_cpp() {
            let spell_id = entry.spell_id as i32;
            let cooldown = entry.start_recovery_time.max(0) as u32;
            let recovery = entry.recovery_time.max(0) as u32;
            let category_recovery = entry.category_recovery_time.max(0) as u32;
            self.cooldowns_by_difficulty_like_cpp.insert(
                (spell_id, entry.difficulty_id),
                (cooldown, recovery, category_recovery),
            );
            if entry.difficulty_id != 0 {
                continue;
            }
            if let Some(spell) = self.spells.get_mut(&spell_id) {
                spell.cooldown_ms = cooldown;
                spell.recovery_time_ms = recovery.max(category_recovery);
            }
        }
    }
    /// [M0.1/#72] Apply DB2 power costs onto already-built SpellInfo rows.
    ///
    /// Mirrors C++ `SpellMgr::LoadSpellInfoStore`, which stores
    /// `SpellPowerEntry` rows in `SpellInfo::PowerCosts` keyed by
    /// `SpellID`/difficulty/order (`SpellMgr.cpp:2550`, `DB2Stores.cpp:301`).
    /// C++ `SpellMgr::LoadSpellInfoStore` copies
    /// `SpellCastingRequirements::RequiresSpellFocus` into an already
    /// constructed `SpellInfo`. It never creates a spell from this table, so a
    /// requirements row for an unknown spell stays inert.
    pub(in crate::spell) fn apply_db2_casting_requirements_like_cpp(
        &mut self,
        spell_casting_requirements_store: &crate::spell_db2::SpellCastingRequirementsStore,
    ) {
        // C++'s DB2 iteration assigns this DIFFICULTY_NONE slot in record-ID
        // order, so a duplicated SpellID resolves to the highest record ID.
        let mut effective_by_spell: HashMap<i32, (u32, u16, u8, u16)> = HashMap::new();
        for entry in spell_casting_requirements_store.entries_like_cpp() {
            effective_by_spell
                .entry(entry.spell_id)
                .and_modify(|current| {
                    if entry.id > current.0 {
                        *current = (
                            entry.id,
                            entry.requires_spell_focus,
                            entry.facing_caster_flags,
                            entry.required_areas_id,
                        );
                    }
                })
                .or_insert((
                    entry.id,
                    entry.requires_spell_focus,
                    entry.facing_caster_flags,
                    entry.required_areas_id,
                ));
        }

        self.spell_focus_requirements_like_cpp = effective_by_spell
            .iter()
            .map(|(&spell_id, &(_, requires_spell_focus, _, _))| {
                (spell_id, u32::from(requires_spell_focus))
            })
            .collect();
        self.spell_facing_caster_flags_like_cpp = effective_by_spell
            .iter()
            .filter_map(|(&spell_id, &(_, _, facing_caster_flags, _))| {
                (facing_caster_flags != 0).then_some((spell_id, facing_caster_flags))
            })
            .collect();
        self.spell_required_areas_id_like_cpp = effective_by_spell
            .iter()
            .filter_map(|(&spell_id, &(_, _, _, required_areas_id))| {
                (required_areas_id != 0).then_some((spell_id, required_areas_id))
            })
            .collect();

        for spell in self.spells.values_mut() {
            spell.requires_spell_focus = effective_by_spell
                .get(&spell.spell_id)
                .map_or(0, |(_, requires_spell_focus, _, _)| {
                    u32::from(*requires_spell_focus)
                });
        }
    }
    pub(in crate::spell) fn apply_db2_power_costs_like_cpp(
        &mut self,
        spell_power_store: &crate::spell_db2::SpellPowerStore,
        spell_power_difficulty_store: &crate::spell_db2::SpellPowerDifficultyStore,
    ) {
        self.power_cost_payload_loaded_like_cpp = true;
        for spell in self.spells.values_mut() {
            spell.power_costs.clear();
        }
        self.power_costs_by_difficulty_like_cpp.clear();

        // C++ walks `sSpellPowerStore` through its record-ID ordered index, so
        // two rows that collide on the same spell and order index must resolve
        // to the highest record ID rather than to a `HashMap` iteration order.
        for power in spell_power_store.entries_by_record_id_like_cpp() {
            if power.spell_id == 0 {
                continue;
            }
            let spell_id = power.spell_id as i32;

            let (difficulty_id, order_index) = spell_power_difficulty_store
                .get(power.id)
                .map(|difficulty| (difficulty.difficulty_id, difficulty.order_index))
                .unwrap_or((0, power.order_index));
            let power_cost = SpellPowerCostInfoLikeCpp {
                order_index,
                power_type: power.power_type,
                mana_cost: power.mana_cost,
                mana_cost_per_level: power.mana_cost_per_level,
                mana_per_second: power.mana_per_second,
                power_cost_pct: power.power_cost_pct,
                power_cost_max_pct: power.power_cost_max_pct,
                power_pct_per_second: power.power_pct_per_second,
                required_aura_spell_id: power.required_aura_spell_id,
                optional_cost: power.optional_cost,
            };

            let by_difficulty = self
                .power_costs_by_difficulty_like_cpp
                .entry((spell_id, difficulty_id))
                .or_default();
            if let Some(existing) = by_difficulty
                .iter_mut()
                .find(|existing| existing.order_index == order_index)
            {
                *existing = power_cost;
            } else {
                by_difficulty.push(power_cost);
            }
            by_difficulty.sort_by_key(|entry| entry.order_index);
        }
        for (&(spell_id, difficulty_id), costs) in &self.power_costs_by_difficulty_like_cpp {
            if difficulty_id == 0
                && let Some(spell) = self.spells.get_mut(&spell_id)
            {
                spell.power_costs = costs.clone();
            }
        }
    }
    /// Look up a spell by ID.
    pub fn get(&self, spell_id: i32) -> Option<&SpellInfo> {
        self.spells.get(&spell_id)
    }
    /// C++ `SpellInfo::Stances` / `StancesNot` for login passive-cast gates.
    pub fn shapeshift_masks_like_cpp(&self, spell_id: i32) -> (u64, u64) {
        self.spell_shapeshift_masks
            .get(&spell_id)
            .copied()
            .unwrap_or((0, 0))
    }
    /// C++ `SpellInfo::IsPassive`, for the represented paths that currently
    /// only need the `SPELL_ATTR0_PASSIVE` gate.
    pub fn is_passive_like_cpp(&self, spell_id: i32) -> bool {
        self.has_attribute0_like_cpp(spell_id, attributes::SPELL_ATTR0_PASSIVE)
    }
    /// C++ `SpellInfo::IsChanneled`.
    pub fn is_channeled_like_cpp(&self, spell_id: i32) -> bool {
        self.has_attribute1_like_cpp(
            spell_id,
            attributes::SPELL_ATTR1_IS_CHANNELLED | attributes::SPELL_ATTR1_IS_SELF_CHANNELLED,
        )
    }
    /// Resolve the C++ `SpellInterrupts` row for one spell/difficulty.
    ///
    /// `SpellMgr::GetSpellInfo` tries the exact map difficulty before walking
    /// `DifficultyEntry::FallbackDifficultyID`. Keep both aura and channel
    /// words coupled to the same selected row rather than merging metadata
    /// across difficulties.
    pub fn interrupt_flags_for_difficulty_like_cpp(
        &self,
        spell_id: i32,
        requested_difficulty_id: u8,
        difficulty_store: Option<&crate::difficulty::DifficultyStore>,
    ) -> Option<([u32; 2], [u32; 2])> {
        let mut difficulty_id = requested_difficulty_id;
        let mut visited = [false; 256];
        loop {
            if let Some(flags) = self
                .spell_interrupt_flags
                .get(&(spell_id, difficulty_id))
                .copied()
            {
                return Some(flags);
            }

            let visited_entry = &mut visited[usize::from(difficulty_id)];
            if *visited_entry {
                return None;
            }
            *visited_entry = true;

            difficulty_id = difficulty_store?.fallback_difficulty_id_like_cpp(difficulty_id)?;
        }
    }
    /// Resolve C++ `SpellInfo::InterruptFlags` (`SpellInterrupts.InterruptFlags`)
    /// through the map difficulty fallback chain.
    pub fn cast_interrupt_flags_for_difficulty_like_cpp(
        &self,
        spell_id: i32,
        requested_difficulty_id: u8,
        difficulty_store: Option<&crate::difficulty::DifficultyStore>,
    ) -> u32 {
        let mut difficulty_id = requested_difficulty_id;
        let mut visited = [false; 256];
        loop {
            if let Some(&flags) = self
                .spell_cast_interrupt_flags
                .get(&(spell_id, difficulty_id))
            {
                return flags;
            }
            let visited_entry = &mut visited[usize::from(difficulty_id)];
            if *visited_entry {
                return 0;
            }
            *visited_entry = true;
            let Some(next) = difficulty_store
                .and_then(|store| store.fallback_difficulty_id_like_cpp(difficulty_id))
            else {
                return if difficulty_id != 0 {
                    self.spell_cast_interrupt_flags
                        .get(&(spell_id, 0))
                        .copied()
                        .unwrap_or(0)
                } else {
                    0
                };
            };
            difficulty_id = next;
        }
    }
    /// C++ `SpellInfo::FacingCasterFlags` from `SpellCastingRequirements.db2`.
    pub fn facing_caster_flags_like_cpp(&self, spell_id: i32) -> u8 {
        self.spell_facing_caster_flags_like_cpp
            .get(&spell_id)
            .copied()
            .unwrap_or(0)
    }
    /// C++ `SpellInfo::RequiredAreasID` from `SpellCastingRequirements.db2`.
    pub fn required_areas_id_like_cpp(&self, spell_id: i32) -> u16 {
        self.spell_required_areas_id_like_cpp
            .get(&spell_id)
            .copied()
            .unwrap_or(0)
    }
    /// Resolve `SpellMisc.RangeIndex` through the map difficulty fallback chain.
    pub fn range_index_for_difficulty_like_cpp(
        &self,
        spell_id: i32,
        requested_difficulty_id: u8,
        difficulty_store: Option<&crate::difficulty::DifficultyStore>,
    ) -> Option<u16> {
        let mut difficulty_id = requested_difficulty_id;
        let mut visited = [false; 256];
        loop {
            if let Some(misc) = self
                .spell_hit_misc_by_difficulty
                .get(&(spell_id, difficulty_id))
            {
                return Some(misc.range_index);
            }
            let visited_entry = &mut visited[usize::from(difficulty_id)];
            if *visited_entry {
                return None;
            }
            *visited_entry = true;
            let Some(next) = difficulty_store
                .and_then(|store| store.fallback_difficulty_id_like_cpp(difficulty_id))
            else {
                return if difficulty_id != 0 {
                    self.spell_hit_misc_by_difficulty
                        .get(&(spell_id, 0))
                        .map(|misc| misc.range_index)
                } else {
                    None
                };
            };
            difficulty_id = next;
        }
    }
    /// C++ `SpellMisc.Speed` and `SpellMisc.LaunchDelay` resolved via
    /// difficulty fallback (`Spell.cpp:855-870`, `2455-2478`).
    pub fn speed_and_launch_delay_for_difficulty_like_cpp(
        &self,
        spell_id: i32,
        requested_difficulty_id: u8,
        difficulty_store: Option<&crate::difficulty::DifficultyStore>,
    ) -> (f32, f32) {
        self.hit_misc_for_difficulty_like_cpp(spell_id, requested_difficulty_id, difficulty_store)
            .map_or((0.0, 0.0), |misc| (misc.speed, misc.launch_delay))
    }

    /// C++ `SpellMisc.DurationIndex` resolved via difficulty fallback.
    pub fn duration_index_for_difficulty_like_cpp(
        &self,
        spell_id: i32,
        requested_difficulty_id: u8,
        difficulty_store: Option<&crate::difficulty::DifficultyStore>,
    ) -> Option<u16> {
        self.hit_misc_for_difficulty_like_cpp(spell_id, requested_difficulty_id, difficulty_store)
            .map(|misc| misc.duration_index)
    }

    fn hit_misc_for_difficulty_like_cpp(
        &self,
        spell_id: i32,
        requested_difficulty_id: u8,
        difficulty_store: Option<&crate::difficulty::DifficultyStore>,
    ) -> Option<&SpellHitMiscRowLikeCpp> {
        let mut difficulty_id = requested_difficulty_id;
        let mut visited = [false; 256];
        loop {
            if let Some(misc) = self
                .spell_hit_misc_by_difficulty
                .get(&(spell_id, difficulty_id))
            {
                return Some(misc);
            }
            let visited_entry = &mut visited[usize::from(difficulty_id)];
            if *visited_entry {
                return None;
            }
            *visited_entry = true;
            let Some(next) = difficulty_store
                .and_then(|store| store.fallback_difficulty_id_like_cpp(difficulty_id))
            else {
                return if difficulty_id != 0 {
                    self.spell_hit_misc_by_difficulty.get(&(spell_id, 0))
                } else {
                    None
                };
            };
            difficulty_id = next;
        }
    }

    /// C++ `SpellCategories.DispelType` resolved via difficulty fallback.
    pub fn dispel_type_for_difficulty_like_cpp(
        &self,
        spell_id: i32,
        requested_difficulty_id: u8,
        difficulty_store: Option<&crate::difficulty::DifficultyStore>,
    ) -> u32 {
        let mut difficulty_id = requested_difficulty_id;
        let mut visited = [false; 256];
        loop {
            if let Some(cat) = self
                .spell_hit_categories_by_difficulty
                .get(&(spell_id, difficulty_id))
            {
                return u32::try_from(cat.dispel_type).unwrap_or(0);
            }
            let visited_entry = &mut visited[usize::from(difficulty_id)];
            if *visited_entry {
                return 0;
            }
            *visited_entry = true;
            let Some(next) = difficulty_store
                .and_then(|store| store.fallback_difficulty_id_like_cpp(difficulty_id))
            else {
                return if difficulty_id != 0 {
                    self.spell_hit_categories_by_difficulty
                        .get(&(spell_id, 0))
                        .and_then(|cat| u32::try_from(cat.dispel_type).ok())
                        .unwrap_or(0)
                } else {
                    0
                };
            };
            difficulty_id = next;
        }
    }

    /// C++ `SpellEffect.EffectAuraPeriod` (ms) resolved via difficulty fallback.
    pub fn effect_aura_period_for_difficulty_like_cpp(
        &self,
        spell_id: i32,
        requested_difficulty_id: u8,
        effect_index: u32,
        difficulty_store: Option<&crate::difficulty::DifficultyStore>,
    ) -> i32 {
        let mut difficulty_id = requested_difficulty_id;
        let mut visited = [false; 256];
        loop {
            if let Some(row) = self
                .spell_hit_effect_mechanics_by_difficulty
                .get(&(spell_id, difficulty_id))
                .and_then(|map| map.get(&effect_index))
            {
                return row.aura_period;
            }
            let visited_entry = &mut visited[usize::from(difficulty_id)];
            if *visited_entry {
                return 0;
            }
            *visited_entry = true;
            let Some(next) = difficulty_store
                .and_then(|store| store.fallback_difficulty_id_like_cpp(difficulty_id))
            else {
                return if difficulty_id != 0 {
                    self.spell_hit_effect_mechanics_by_difficulty
                        .get(&(spell_id, 0))
                        .and_then(|map| map.get(&effect_index))
                        .map_or(0, |row| row.aura_period)
                } else {
                    0
                };
            };
            difficulty_id = next;
        }
    }

    /// C++ `SpellInfo::HasAuraInterruptFlag` for the two
    /// `SpellAuraInterruptFlags` words loaded from difficulty zero.
    ///
    /// Transitional callers without map context retain the original base-row
    /// behavior; live paths should call the difficulty-aware variant.
    pub fn aura_interrupt_flags_like_cpp(&self, spell_id: i32) -> Option<[u32; 2]> {
        self.aura_interrupt_flags_for_difficulty_like_cpp(spell_id, 0, None)
    }
}
