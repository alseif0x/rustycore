use super::*;

pub(crate) struct SpellAcquisitionSqlOverlaySourceBridgeLikeCpp<'a> {
    pub(crate) persistence: &'a dyn SpellAcquisitionStartupPersistencePortLikeCpp,
}

pub(crate) fn persistence_table_like_cpp(
    table: SpellAcquisitionTableLikeCpp,
) -> SpellAcquisitionHotfixTablePersistenceLikeCpp {
    match table {
        SpellAcquisitionTableLikeCpp::SpellEffect => {
            SpellAcquisitionHotfixTablePersistenceLikeCpp::SpellEffect
        }
        SpellAcquisitionTableLikeCpp::SpellLearnSpell => {
            SpellAcquisitionHotfixTablePersistenceLikeCpp::SpellLearnSpell
        }
        SpellAcquisitionTableLikeCpp::SpellMisc => {
            SpellAcquisitionHotfixTablePersistenceLikeCpp::SpellMisc
        }
        SpellAcquisitionTableLikeCpp::SpellLevels => {
            SpellAcquisitionHotfixTablePersistenceLikeCpp::SpellLevels
        }
        SpellAcquisitionTableLikeCpp::Talent => {
            SpellAcquisitionHotfixTablePersistenceLikeCpp::Talent
        }
        SpellAcquisitionTableLikeCpp::SummonProperties => {
            SpellAcquisitionHotfixTablePersistenceLikeCpp::SummonProperties
        }
        SpellAcquisitionTableLikeCpp::BattlePetSpecies => {
            SpellAcquisitionHotfixTablePersistenceLikeCpp::BattlePetSpecies
        }
    }
}

pub(crate) fn overlay_row_like_cpp(
    table: SpellAcquisitionTableLikeCpp,
    row: SpellAcquisitionHotfixPersistenceRowLikeCpp,
) -> Result<SpellAcquisitionSqlOverlayRowLikeCpp> {
    let (integer_columns, float_columns_bits) = match (table, row) {
        (
            SpellAcquisitionTableLikeCpp::SpellEffect,
            SpellAcquisitionHotfixPersistenceRowLikeCpp::SpellEffect(row),
        ) => {
            let integers = vec![
                row.record_id,
                row.difficulty_id,
                row.effect_index,
                row.effect,
                row.effect_base_points,
                row.effect_die_sides,
                row.effect_trigger_spell,
                row.effect_misc_value[0],
                row.effect_misc_value[1],
                row.implicit_target[0],
                row.implicit_target[1],
                None,
                None,
                row.spell_id,
                row.effect_chain_targets,
                None,
                None,
                row.effect_item_type,
                row.effect_aura,
                row.effect_mechanic,
                row.effect_attributes,
            ];
            let mut floats = vec![None; integers.len()];
            floats[11] = row.coefficient_bits;
            floats[12] = row.variance_bits;
            floats[15] = row.effect_points_per_resource_bits;
            floats[16] = row.effect_real_points_per_level_bits;
            (integers, floats)
        }
        (
            SpellAcquisitionTableLikeCpp::SpellLearnSpell,
            SpellAcquisitionHotfixPersistenceRowLikeCpp::SpellLearnSpell(row),
        ) => (
            vec![
                row.record_id,
                row.spell_id,
                row.learn_spell_id,
                row.overrides_spell_id,
            ],
            vec![None; 4],
        ),
        (
            SpellAcquisitionTableLikeCpp::SpellMisc,
            SpellAcquisitionHotfixPersistenceRowLikeCpp::SpellMisc(row),
        ) => (
            vec![
                row.record_id,
                row.attributes[0],
                row.attributes[1],
                row.difficulty_id,
                row.show_future_spell_player_condition_id,
                row.spell_id,
            ],
            vec![None; 6],
        ),
        (
            SpellAcquisitionTableLikeCpp::SpellLevels,
            SpellAcquisitionHotfixPersistenceRowLikeCpp::SpellLevels(row),
        ) => (
            vec![
                row.record_id,
                row.difficulty_id,
                row.base_level,
                row.spell_level,
                row.spell_id,
            ],
            vec![None; 5],
        ),
        (
            SpellAcquisitionTableLikeCpp::Talent,
            SpellAcquisitionHotfixPersistenceRowLikeCpp::Talent(row),
        ) => {
            let mut integers = Vec::with_capacity(10);
            integers.push(row.record_id);
            integers.extend(row.spell_rank);
            (integers, vec![None; 10])
        }
        (
            SpellAcquisitionTableLikeCpp::SummonProperties,
            SpellAcquisitionHotfixPersistenceRowLikeCpp::SummonProperties(row),
        ) => (vec![row.record_id, row.slot, row.flags_1], vec![None; 3]),
        (
            SpellAcquisitionTableLikeCpp::BattlePetSpecies,
            SpellAcquisitionHotfixPersistenceRowLikeCpp::BattlePetSpecies(row),
        ) => (vec![row.record_id, row.creature_id], vec![None; 2]),
        _ => {
            return Err(anyhow::anyhow!(
                "spell-acquisition overlay returned the wrong typed row family"
            ));
        }
    };
    Ok(SpellAcquisitionSqlOverlayRowLikeCpp {
        integer_columns,
        float_columns_bits,
    })
}

impl SpellAcquisitionSqlOverlaySourceLikeCpp for SpellAcquisitionSqlOverlaySourceBridgeLikeCpp<'_> {
    fn load_overlay_like_cpp(
        &self,
        table: SpellAcquisitionTableLikeCpp,
        official: bool,
    ) -> SpellAcquisitionSqlOverlayFutureLikeCpp<'_> {
        Box::pin(async move {
            match self
                .persistence
                .load_hotfix_overlay_like_cpp(persistence_table_like_cpp(table), official)
                .await
            {
                SpellAcquisitionStartupLoadOutcomeLikeCpp::Loaded(rows) => rows
                    .into_iter()
                    .map(|row| overlay_row_like_cpp(table, row))
                    .collect(),
                SpellAcquisitionStartupLoadOutcomeLikeCpp::Failed { reason } => {
                    Err(anyhow::anyhow!(reason))
                }
            }
        })
    }
}

pub(crate) fn loaded_startup_like_cpp<T>(
    outcome: SpellAcquisitionStartupLoadOutcomeLikeCpp<T>,
) -> Result<T> {
    match outcome {
        SpellAcquisitionStartupLoadOutcomeLikeCpp::Loaded(value) => Ok(value),
        SpellAcquisitionStartupLoadOutcomeLikeCpp::Failed { reason } => {
            Err(anyhow::anyhow!(reason))
        }
    }
}

pub(crate) async fn load_serverside_spell_effects_like_cpp<
    RegularSpellExists,
    DifficultyExists,
    RadiusExists,
>(
    persistence: &dyn SpellAcquisitionStartupPersistencePortLikeCpp,
    regular_spell_exists: RegularSpellExists,
    difficulty_exists: DifficultyExists,
    radius_exists: RadiusExists,
) -> Result<wow_data::ServersideSpellEffectLoadOutcomeLikeCpp>
where
    RegularSpellExists: FnMut(u32) -> bool,
    DifficultyExists: FnMut(u32) -> bool,
    RadiusExists: FnMut(u32) -> bool,
{
    let rows = loaded_startup_like_cpp(persistence.load_serverside_spell_effects_like_cpp().await)?
        .into_iter()
        .map(|row| wow_data::ServersideSpellEffectRowLikeCpp {
            spell_id: row.spell_id,
            effect_index: row.effect_index,
            difficulty_id: row.difficulty_id,
            effect: row.effect,
            effect_aura: row.effect_aura,
            effect_amplitude: row.effect_amplitude,
            effect_attributes: row.effect_attributes,
            effect_aura_period: row.effect_aura_period,
            effect_bonus_coefficient: row.effect_bonus_coefficient,
            effect_chain_amplitude: row.effect_chain_amplitude,
            effect_chain_targets: row.effect_chain_targets,
            effect_item_type: row.effect_item_type,
            effect_mechanic: row.effect_mechanic,
            effect_points_per_resource: row.effect_points_per_resource,
            effect_pos_facing: row.effect_pos_facing,
            effect_real_points_per_level: row.effect_real_points_per_level,
            effect_trigger_spell: row.effect_trigger_spell,
            bonus_coefficient_from_ap: row.bonus_coefficient_from_ap,
            pvp_multiplier: row.pvp_multiplier,
            coefficient: row.coefficient,
            variance: row.variance,
            resource_coefficient: row.resource_coefficient,
            group_size_base_points_coefficient: row.group_size_base_points_coefficient,
            effect_base_points: row.effect_base_points,
            effect_misc_value_1: row.effect_misc_value[0],
            effect_misc_value_2: row.effect_misc_value[1],
            effect_radius_index_1: row.effect_radius_index[0],
            effect_radius_index_2: row.effect_radius_index[1],
            effect_spell_class_mask: row.effect_spell_class_mask,
            implicit_target_1: row.implicit_target[0],
            implicit_target_2: row.implicit_target[1],
        });
    Ok(
        wow_data::ServersideSpellEffectStoreLikeCpp::from_rows_like_cpp(
            rows,
            regular_spell_exists,
            difficulty_exists,
            radius_exists,
        ),
    )
}

pub(crate) async fn load_serverside_spells_like_cpp<RegularSpellExists>(
    persistence: &dyn SpellAcquisitionStartupPersistencePortLikeCpp,
    effects: &wow_data::ServersideSpellEffectStoreLikeCpp,
    regular_spell_exists: RegularSpellExists,
) -> Result<wow_data::ServersideSpellLoadOutcomeLikeCpp>
where
    RegularSpellExists: FnMut(u32) -> bool,
{
    let rows = loaded_startup_like_cpp(persistence.load_serverside_spells_like_cpp().await)?
        .into_iter()
        .map(|row| wow_data::ServersideSpellRowLikeCpp {
            spell_id: row.spell_id,
            difficulty_id: row.difficulty_id,
            category_id: row.category_id,
            dispel: row.dispel,
            mechanic: row.mechanic,
            attributes: row.attributes,
            attributes_ex: row.attributes_ex,
            stances: row.stances,
            stances_not: row.stances_not,
            targets: row.targets,
            target_creature_type: row.target_creature_type,
            requires_spell_focus: row.requires_spell_focus,
            facing_caster_flags: row.facing_caster_flags,
            caster_aura_state: row.caster_aura_state,
            target_aura_state: row.target_aura_state,
            exclude_caster_aura_state: row.exclude_caster_aura_state,
            exclude_target_aura_state: row.exclude_target_aura_state,
            caster_aura_spell: row.caster_aura_spell,
            target_aura_spell: row.target_aura_spell,
            exclude_caster_aura_spell: row.exclude_caster_aura_spell,
            exclude_target_aura_spell: row.exclude_target_aura_spell,
            caster_aura_type: row.caster_aura_type,
            target_aura_type: row.target_aura_type,
            exclude_caster_aura_type: row.exclude_caster_aura_type,
            exclude_target_aura_type: row.exclude_target_aura_type,
            casting_time_index: row.casting_time_index,
            recovery_time: row.recovery_time,
            category_recovery_time: row.category_recovery_time,
            start_recovery_category: row.start_recovery_category,
            start_recovery_time: row.start_recovery_time,
            interrupt_flags: row.interrupt_flags,
            aura_interrupt_flags: row.aura_interrupt_flags,
            channel_interrupt_flags: row.channel_interrupt_flags,
            proc_flags: row.proc_flags,
            proc_chance: row.proc_chance,
            proc_charges: row.proc_charges,
            proc_cooldown: row.proc_cooldown,
            proc_base_ppm: row.proc_base_ppm,
            max_level: row.max_level,
            base_level: row.base_level,
            spell_level: row.spell_level,
            duration_index: row.duration_index,
            range_index: row.range_index,
            speed: row.speed,
            launch_delay: row.launch_delay,
            stack_amount: row.stack_amount,
            equipped_item_class: row.equipped_item_class,
            equipped_item_sub_class_mask: row.equipped_item_sub_class_mask,
            equipped_item_inventory_type_mask: row.equipped_item_inventory_type_mask,
            content_tuning_id: row.content_tuning_id,
            spell_name: row.spell_name,
            cone_angle: row.cone_angle,
            cone_width: row.cone_width,
            max_target_level: row.max_target_level,
            max_affected_targets: row.max_affected_targets,
            spell_family_name: row.spell_family_name,
            spell_family_flags: row.spell_family_flags,
            dmg_class: row.dmg_class,
            prevention_type: row.prevention_type,
            area_group_id: row.area_group_id,
            school_mask: row.school_mask,
            charge_category_id: row.charge_category_id,
        });
    Ok(wow_data::ServersideSpellStoreLikeCpp::from_rows_like_cpp(
        rows,
        effects,
        regular_spell_exists,
    ))
}
