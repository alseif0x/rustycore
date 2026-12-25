// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Player save-request projection assembly from canonical Player and session inputs.

use super::*;

pub(super) fn player_save_header_like_cpp(player: &Player) -> PlayerSaveToDbSnapshotLikeCpp {
    let teleport = &player.gameplay_state().teleport;
    let destination = (teleport.recovery != wow_entities::PlayerTransferRecovery::Terminal)
        .then(|| {
            teleport
                .far_destination
                .map(|(map, position)| (u16::try_from(map).unwrap_or(u16::MAX), position))
                .or_else(|| {
                    teleport
                        .near_pending
                        .then_some(teleport.near_destination)
                        .flatten()
                })
        })
        .flatten();
    let (map_id, instance_id, position) = if let Some((map_id, position)) = destination {
        (map_id, 0, position)
    } else {
        // C++ Player.cpp:19480-19514 reads the Player's location. ResetMap
        // (Object.cpp:1814) retains map/instance even while detached.
        (
            player.unit().world().map_id() as u16,
            player.unit().world().instance_id(),
            player.unit().world().position(),
        )
    };
    let unit = player.unit();
    let max_health = unit.data().max_health.clamp(1, u64::from(u32::MAX)) as u32;
    // C++ Player::SaveToDB writes GetHealth() directly regardless of map
    // residence (Player.cpp:19422, 19557); BuildPlayerRepop leaves a ghost at
    // health 1, so neither liveness nor Detached residence clamps save health.
    let health = unit.data().health.min(u64::from(u32::MAX)) as u32;
    PlayerSaveToDbSnapshotLikeCpp {
        guid: player.guid(),
        map_id,
        instance_id,
        position,
        level: unit.data().level as u8, // C++ Unit::GetLevel (Unit.h:733).
        xp: player.active_data().xp.max(0) as u32,
        money: player.money(),
        health,
        max_health,
        powers: loaded_character_power_snapshot_like_cpp(unit.data().power),
    }
}

pub(super) fn request(
    core: &SessionCore,
    talent_store: Option<&wow_data::TalentStore>,
    spell_store: Option<&wow_data::SpellStore>,
    chr_races_store: Option<&wow_data::character_progression::ChrRacesStore>,
    difficulty_store: Option<&wow_data::DifficultyStore>,
    item_effect_store: Option<&wow_data::ItemEffectStore>,
    enchantment_store: Option<&wow_data::SpellItemEnchantmentStore>,
    currency_types_store: Option<&wow_data::CurrencyTypesStore>,
    quest_statuses: Option<Vec<wow_persistence::PlayerQuestStatusPersistenceRequestLikeCpp>>,
    player: &Player,
    snapshot: &PlayerSaveToDbSnapshotLikeCpp,
    inputs: &PlayerSaveSessionInputsLikeCpp<'_>,
) -> Option<PlayerCharacterSaveRequestLikeCpp> {
    let game = player.gameplay_state();
    let mut player_flags = player.data().player_flags;
    let visible_resting = if game.rest.is_location_initialized_like_cpp() {
        if game.rest.is_resting_by_flag_like_cpp() {
            player_flags |= crate::session::PLAYER_FLAGS_RESTING_LIKE_CPP;
        } else {
            player_flags &= !crate::session::PLAYER_FLAGS_RESTING_LIKE_CPP;
        }
        game.rest.is_resting_by_flag_like_cpp()
    } else {
        player_flags & crate::session::PLAYER_FLAGS_RESTING_LIKE_CPP != 0
    };
    let skills: std::collections::HashMap<_, _> = player
        .skill_records_like_cpp()
        .iter()
        .filter_map(crate::session::represented_player_skill_record_like_cpp)
        .map(|row| (row.skill_id, row))
        .collect();
    let guid_counter = snapshot.guid.counter() as u64;
    let powers = character_power_snapshot_values_like_cpp(&snapshot.powers);
    let (dungeon_difficulty, raid_difficulty, legacy_raid_difficulty) =
        player.difficulty_preferences_like_cpp();
    let character = PlayerCharacterSnapshotSaveLikeCpp {
        position: PlayerPositionSaveLikeCpp {
            x: snapshot.position.x,
            y: snapshot.position.y,
            z: snapshot.position.z,
            orientation: snapshot.position.orientation,
            map_id: snapshot.map_id,
            instance_id: snapshot.instance_id,
            zone_id: game.world_local.zone_id_like_cpp() as u16,
        },
        level: snapshot.level,
        xp: snapshot.xp,
        money: snapshot.money,
        rest_state: game.rest.rest_state_like_cpp(),
        player_flags: player_flags,
        rest_bonus: game.rest.rest_bonus_like_cpp(),
        logout_time: inputs.now_unix_secs.max(0) as u64,
        is_logout_resting: visible_resting,
        health: snapshot.health,
        powers,
        talent_reset_cost: game.talents.reset_talents_cost_like_cpp(),
        talent_reset_time: game.talents.reset_talents_time_secs_like_cpp(),
        active_talent_group: game.talents.active_group_like_cpp(),
        bonus_talent_groups: game.talents.bonus_groups_like_cpp(),
        explored_zones: wow_entities::explored_zones_db_string_from_blocks_like_cpp(
            player.explored_zones_blocks_like_cpp(),
        ),
        dungeon_difficulty,
        raid_difficulty,
        legacy_raid_difficulty,
        at_login_flags: player.persistent_capability_state_like_cpp().at_login_flags,
        death_expire_time: player.resurrection_state_like_cpp().death_expire_time,
    };

    // C++ Item::SaveToDB (Item.cpp:383-425) persists durability for an
    // existing item row. Capture only that field; other Item writes retain
    // their current owners and transaction fences.
    let mut item_durability = item_capture::capture_durability(player);
    let inventory_items = if player
        .inventory_runtime_like_cpp()
        .equipment_inventory_authority_complete_like_cpp()
    {
        let rows = item_capture::capture_item_saves(player, item_effect_store, enchantment_store)?;
        if let Some(durability) = item_durability.as_mut() {
            let covered = rows.iter().map(|row| row.item_guid).collect::<HashSet<_>>();
            durability.retain(|row| !covered.contains(&row.item_guid));
        }
        Some(rows)
    } else {
        None
    };

    let currencies = currency::capture(player, currency_types_store, guid_counter);

    let resurrection_sickness =
        resurrection_sickness::capture(player, chr_races_store, spell_store, difficulty_store);
    let ghost_wisp = ghost_wisp::capture(player, spell_store, difficulty_store);
    let general_auras = general_auras::capture(
        player,
        chr_races_store,
        spell_store,
        difficulty_store,
        resurrection_sickness.as_ref(),
        ghost_wisp.as_ref(),
    );

    let spell_runtime = Some(&game.spells);
    let spells = if let Some(spells) = (game.spells.rows_loaded_like_cpp()
        && game.spells.rows_complete_like_cpp())
    .then(|| {
        game.spells
            .rows_like_cpp()
            .iter()
            .map(|(&id, row)| {
                (
                    id,
                    PlayerSpellSaveLikeCpp {
                        spell_id: row.spell_id,
                        active: row.active,
                        disabled: row.disabled,
                        dependent: row.dependent,
                        favorite: row.favorite,
                        state: match row.state {
                            PlayerSpellLoadState::Unchanged => PlayerSpellStateLikeCpp::Unchanged,
                            PlayerSpellLoadState::Changed => PlayerSpellStateLikeCpp::Changed,
                            PlayerSpellLoadState::New => PlayerSpellStateLikeCpp::New,
                            PlayerSpellLoadState::Removed => PlayerSpellStateLikeCpp::Removed,
                            PlayerSpellLoadState::Temporary => PlayerSpellStateLikeCpp::Temporary,
                        },
                    },
                )
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    }) {
        Some(PlayerSpellSaveGroupLikeCpp::Complete {
            rows: spells.into_values().collect(),
            fallback_rows_were_present: spell_runtime
                .as_ref()
                .is_some_and(|runtime| !runtime.fallback_rows_like_cpp().is_empty()),
        })
    } else if spell_runtime
        .as_ref()
        .is_some_and(|runtime| !runtime.fallback_rows_like_cpp().is_empty())
    {
        Some(PlayerSpellSaveGroupLikeCpp::Fallback {
            rows: spell_runtime
                .as_ref()
                .expect("non-empty fallback spell runtime")
                .fallback_rows_like_cpp()
                .values()
                .map(|spell| PlayerFallbackSpellSaveLikeCpp {
                    spell_id: spell.spell_id,
                    active: spell.active,
                    dependent: spell.dependent,
                })
                .collect(),
        })
    } else {
        None
    };

    let skills = if player.skill_records_complete_like_cpp()
        && player
            .occupied_skill_slots_like_cpp()
            .is_some_and(|count| skills.len() == usize::from(count))
    {
        Some((player.non_durable_skill_tombstones_like_cpp(), &skills)).map(
            |(tombstones, records)| {
                records
                    .values()
                    .filter(|skill| {
                        skill.state != RepresentedPlayerSkillStateLikeCpp::Deleted
                            && !tombstones.contains(&skill.skill_id)
                    })
                    .map(|skill| PlayerSkillSaveLikeCpp {
                        skill_id: skill.skill_id,
                        value: skill.value,
                        max: skill.max,
                        profession_slot: skill.profession_slot,
                    })
                    .collect()
            },
        )
    } else {
        None
    };

    let talent_runtime = Some(&game.talents);
    let glyphs = if talent_runtime
        .as_ref()
        .is_some_and(|runtime| runtime.glyphs_loaded_like_cpp())
    {
        Some(
            talent_runtime
                .as_ref()
                .expect("checked canonical glyph authority")
                .glyph_groups_like_cpp()
                .enumerate()
                .flat_map(|(talent_group, glyphs)| {
                    glyphs
                        .iter()
                        .copied()
                        .enumerate()
                        .map(move |(glyph_slot, glyph_id)| PlayerGlyphSaveLikeCpp {
                            talent_group: talent_group as u8,
                            glyph_slot: glyph_slot as u8,
                            glyph_id,
                        })
                })
                .collect(),
        )
    } else {
        None
    };

    let talents = if talent_runtime
        .as_ref()
        .is_some_and(|runtime| runtime.talents_loaded_like_cpp())
    {
        let mut rows = Vec::new();
        for (talent_group, talents) in talent_runtime
            .as_ref()
            .expect("checked canonical talent authority")
            .talent_groups_like_cpp()
            .enumerate()
        {
            for (talent_id, rank) in talents {
                if represented_talent_for_save_like_cpp(
                    talent_store,
                    spell_store,
                    *talent_id,
                    *rank,
                ) {
                    rows.push(PlayerTalentSaveLikeCpp {
                        talent_id: *talent_id,
                        rank: *rank,
                        talent_group: talent_group as u8,
                    });
                }
            }
        }
        Some(rows)
    } else {
        None
    };

    let spell_history = Some(&player.unit().subsystems().spells.history);
    let spell_cooldowns = if spell_history
        .as_ref()
        .is_some_and(|history| history.cooldowns_loaded)
    {
        Some(
            spell_history
                .as_ref()
                .expect("loaded history resolved above")
                .cooldowns
                .values()
                .map(|cooldown| PlayerSpellCooldownSaveLikeCpp {
                    spell_id: cooldown.spell_id,
                    item_id: cooldown.item_id,
                    cooldown_end_unix_secs: (cooldown.cooldown_end_ms / 1_000).min(i64::MAX as u64)
                        as i64,
                    category_id: cooldown.category_id,
                    category_end_unix_secs: (cooldown.category_end_ms / 1_000).min(i64::MAX as u64)
                        as i64,
                })
                .collect(),
        )
    } else {
        None
    };

    let spell_charges = if spell_history
        .as_ref()
        .is_some_and(|history| history.charges_loaded)
    {
        Some(
            spell_history
                .as_ref()
                .expect("loaded history resolved above")
                .charges
                .iter()
                .flat_map(|(&category_id, charges)| {
                    charges
                        .iter()
                        .map(move |charge| PlayerSpellChargeSaveLikeCpp {
                            category_id,
                            recharge_start_unix_secs: (charge.recharge_start_ms / 1_000)
                                .min(i64::MAX as u64)
                                as i64,
                            recharge_end_unix_secs: (charge.recharge_end_ms / 1_000)
                                .min(i64::MAX as u64)
                                as i64,
                        })
                })
                .collect(),
        )
    } else {
        None
    };

    let action_buttons = if let Some(action_buttons) = player
        .action_buttons_loaded_like_cpp()
        .then(|| player.action_buttons_snapshot_like_cpp())
    {
        let (spec, trait_config_id) = (game.talents.active_group_like_cpp(), 0);
        Some(PlayerActionButtonsSaveLikeCpp {
            spec,
            trait_config_id,
            rows: action_buttons
                .iter()
                .copied()
                .enumerate()
                .filter_map(|(button, packed_action)| {
                    if packed_action == 0 {
                        return None;
                    }
                    Some(PlayerActionButtonSaveLikeCpp {
                        button: u8::try_from(button).ok()?,
                        packed_action,
                    })
                })
                .collect(),
        })
    } else {
        None
    };

    let equipment_sets = match (
        &game.equipment_sets,
        game.equipment_sets.is_loaded_like_cpp(),
    ) {
        (sets, true) => Some(
            sets.sets_like_cpp()
                .values()
                .map(|equipment_set| PlayerEquipmentSetSaveLikeCpp {
                    set_guid: equipment_set.guid,
                    set_id: equipment_set.set_id,
                    set_type: match equipment_set.set_type {
                        EntitiesPlayerEquipmentSetTypeLikeCpp::Equipment => {
                            PlayerEquipmentSetTypeLikeCpp::Equipment
                        }
                        EntitiesPlayerEquipmentSetTypeLikeCpp::Transmog => {
                            PlayerEquipmentSetTypeLikeCpp::Transmog
                        }
                    },
                    state: match equipment_set.state {
                        PlayerEquipmentSetUpdateStateLikeCpp::Unchanged => {
                            PlayerEquipmentSetStateLikeCpp::Unchanged
                        }
                        PlayerEquipmentSetUpdateStateLikeCpp::Changed => {
                            PlayerEquipmentSetStateLikeCpp::Changed
                        }
                        PlayerEquipmentSetUpdateStateLikeCpp::New => {
                            PlayerEquipmentSetStateLikeCpp::New
                        }
                        PlayerEquipmentSetUpdateStateLikeCpp::Deleted => {
                            PlayerEquipmentSetStateLikeCpp::Deleted
                        }
                    },
                    name: equipment_set.set_name.clone(),
                    icon: equipment_set.set_icon.clone(),
                    ignore_mask: equipment_set.ignore_mask,
                    assigned_spec_index: equipment_set.assigned_spec_index,
                    pieces: equipment_set
                        .pieces
                        .iter()
                        .map(|guid| guid.counter() as u64)
                        .collect(),
                    appearances: equipment_set.appearances.to_vec(),
                    enchants: equipment_set.enchants,
                })
                .collect(),
        ),
        _ => None,
    };

    let void_storage = match Some((&game.void_storage_items, game.void_storage_loaded)) {
        Some((items, true)) => Some(
            items
                .iter()
                .enumerate()
                .map(|(slot, item)| PlayerVoidStorageSlotSaveLikeCpp {
                    slot: u8::try_from(slot).expect("void-storage slot fits u8"),
                    item: item.as_ref().map(|item| PlayerVoidStorageSaveLikeCpp {
                        item_id: item.item_id,
                        item_entry: item.item_entry,
                        creator_guid: item.creator_guid.counter() as u64,
                        fixed_scaling_level: item.fixed_scaling_level,
                        random_properties_id: item.random_properties_id,
                        random_properties_seed: item.random_properties_seed,
                        context: item.context,
                    }),
                })
                .collect(),
        ),
        _ => None,
    };

    // `quest_statuses` was projected from the canonical Player dirty map before
    // this request builder; loaded-but-clean status rows remain untouched.

    let tutorials = if *inputs.tutorials_changed {
        if *inputs.tutorials_loaded_coherently {
            Some(PlayerTutorialsSaveLikeCpp {
                tutorials: *inputs.tutorials,
                already_persisted: *inputs.tutorials_loaded_from_db,
            })
        } else {
            None
        }
    } else {
        None
    };

    let instance_lock_times = game
        .instance_reset_times
        .iter()
        .map(
            |(&instance_id, &release_time)| PlayerInstanceLockTimeSaveLikeCpp {
                instance_id,
                release_time,
            },
        )
        .collect();
    let session_secs: u32 = inputs
        .login_time
        .as_ref()
        .map(|time| time.elapsed().as_secs() as u32)
        .unwrap_or(0);
    let played_time = PlayerPlayedTimeSaveLikeCpp {
        total_time: inputs.total_played_time.saturating_add(session_secs),
        level_time: inputs.level_played_time.saturating_add(session_secs),
    };

    let reputations = wow_progression::ReputationMgrLikeCpp::borrowing_like_cpp(&game.reputation)
        .pending_save_rows_like_cpp()
        .into_iter()
        .map(
            |(faction_id, standing, flags)| PlayerReputationSaveLikeCpp {
                faction_id,
                standing,
                flags,
            },
        )
        .collect();

    let cuf_profiles = match Some((&game.cuf_profiles, game.cuf_profiles_loaded)) {
        Some((profiles, true)) => Some(
            (0..wow_packet::packets::misc::MAX_CUF_PROFILES_LIKE_CPP)
                .map(|id| PlayerCufProfileSlotSaveLikeCpp {
                    profile_id: id as u8,
                    profile: profiles.get(id).and_then(Option::as_ref).map(|profile| {
                        PlayerCufProfileSaveLikeCpp {
                            profile_name: profile.profile_name.clone(),
                            frame_height: profile.frame_height,
                            frame_width: profile.frame_width,
                            sort_by: profile.sort_by,
                            health_text: profile.health_text,
                            bool_options: profile.bool_options,
                            top_point: profile.top_point,
                            bottom_point: profile.bottom_point,
                            left_point: profile.left_point,
                            top_offset: profile.top_offset,
                            bottom_offset: profile.bottom_offset,
                            left_offset: profile.left_offset,
                        }
                    }),
                })
                .collect(),
        ),
        _ => None,
    };

    let mut trait_configs = player
        .spell_runtime_like_cpp()
        .trait_config_rows_like_cpp()
        .iter()
        .filter_map(|(&trait_config_id, row)| match row.save_state {
            PlayerTraitConfigSaveState::Changed => {
                let details = row.details.as_ref()?;
                let (config_type, chr_specialization_id, combat_config_flags) = row.header;
                Some((
                    trait_config_id,
                    PlayerTraitConfigSaveMutationLikeCpp::Changed {
                        trait_config_id,
                        config_type,
                        chr_specialization_id,
                        combat_config_flags,
                        local_identifier: details.local_identifier,
                        skill_line_id: details.skill_line_id,
                        trait_system_id: details.trait_system_id,
                        name: details.name.clone(),
                        entries: details
                            .entries
                            .iter()
                            .map(|entry| PlayerTraitEntrySaveLikeCpp {
                                trait_node_id: entry.trait_node_id,
                                trait_node_entry_id: entry.trait_node_entry_id,
                                rank: entry.rank,
                                granted_ranks: entry.granted_ranks,
                            })
                            .collect(),
                    },
                ))
            }
            PlayerTraitConfigSaveState::Removed => Some((
                trait_config_id,
                PlayerTraitConfigSaveMutationLikeCpp::Removed { trait_config_id },
            )),
            PlayerTraitConfigSaveState::Unchanged => None,
        })
        .collect::<Vec<_>>();
    trait_configs.sort_by_key(|(id, _)| *id);
    let trait_configs = trait_configs
        .into_iter()
        .map(|(_, mutation)| mutation)
        .collect();

    let eff = player.effective_combat_stats_like_cpp();
    let stats = (eff.max_health > 0 && snapshot.level > 0).then(|| {
        let max_powers_raw = player.unit().data().max_power;
        let mut max_powers = [0u32; 10];
        for (idx, slot) in max_powers.iter_mut().enumerate() {
            *slot = max_powers_raw.get(idx).copied().unwrap_or(0).max(0) as u32;
        }
        wow_persistence::PlayerCharacterStatsSaveLikeCpp {
            max_health: eff.max_health.max(0) as u32,
            max_powers,
            strength: eff.stats[0].max(0) as u32,
            agility: eff.stats[1].max(0) as u32,
            stamina: eff.stats[2].max(0) as u32,
            intellect: eff.stats[3].max(0) as u32,
            armor: eff.armor.max(0) as u32,
            res_holy: eff.resistances[1].max(0) as u32,
            res_fire: eff.resistances[2].max(0) as u32,
            res_nature: eff.resistances[3].max(0) as u32,
            res_frost: eff.resistances[4].max(0) as u32,
            res_shadow: eff.resistances[5].max(0) as u32,
            res_arcane: eff.resistances[6].max(0) as u32,
            block_pct: eff.block_pct,
            dodge_pct: eff.dodge_pct,
            parry_pct: eff.parry_pct,
            crit_pct: eff.crit_pct,
            ranged_crit_pct: eff.ranged_crit_pct,
            spell_crit_pct: eff.spell_crit_pct.iter().copied().fold(0.0f32, f32::max),
            attack_power: eff.attack_power.max(0) as u32,
            ranged_attack_power: eff.ranged_attack_power.max(0) as u32,
            spell_power: eff.spell_power.max(0) as u32,
            resilience: 0,
            mastery: 0.0,
            versatility: eff.versatility_bonus as i32,
        }
    });

    Some(PlayerCharacterSaveRequestLikeCpp {
        player_guid: guid_counter,
        account_id: core.account_id,
        wall_clock_unix_secs: inputs.now_unix_secs,
        character,
        item_durability,
        inventory_items,
        currencies,
        resurrection_sickness,
        ghost_wisp,
        general_auras,
        spells,
        skills,
        glyphs,
        talents,
        spell_cooldowns,
        spell_charges,
        action_buttons,
        equipment_sets,
        void_storage,
        quest_statuses,
        tutorials,
        instance_lock_times,
        played_time,
        reputations,
        cuf_profiles,
        trait_configs,
        stats,
    })
}

fn represented_talent_for_save_like_cpp(
    talent_store: Option<&wow_data::TalentStore>,
    spell_store: Option<&wow_data::SpellStore>,
    talent_id: u32,
    rank: u8,
) -> bool {
    let Some(talent) = talent_store.and_then(|store| store.get(talent_id)) else {
        return false;
    };
    let Some(spell_id) = talent.spell_rank.get(usize::from(rank)).copied() else {
        return false;
    };
    if spell_id <= 0 {
        return false;
    }
    let Some(spell_store) = spell_store else {
        return true;
    };
    wow_data::represented_spell_valid_with_seen_like_cpp(spell_store, spell_id, &mut HashSet::new())
}
