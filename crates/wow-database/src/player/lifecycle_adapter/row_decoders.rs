//! Fail-closed C++ `Field` row decoders for player lifecycle reads (#1472).

use anyhow::{Result, bail};
use wow_persistence::{
    AccountHeirloomLoadRowLikeCpp, AccountMaskBlockLikeCpp, AccountMountLoadRowLikeCpp,
    AccountToyLoadRowLikeCpp, LOOT_MONEY_CRITERION, PlayerAchievementCompletionLoadRowLikeCpp,
    PlayerAchievementDataLoadLikeCpp, PlayerActionButtonLoadRowLikeCpp,
    PlayerBagInventoryLoadRowLikeCpp, PlayerBattlegroundLocationLoadRowLikeCpp,
    PlayerCharacterAuraEffectLoadRowLikeCpp, PlayerCharacterAuraLoadRowLikeCpp,
    PlayerCorpseLocationLoadRow, PlayerCriteriaProgressLoadRowLikeCpp,
    PlayerCufProfileLoadRowLikeCpp, PlayerCurrencyLoadRowLikeCpp,
    PlayerCustomizationLoadRowLikeCpp, PlayerDeclinedNamesLoadRowLikeCpp,
    PlayerEquipmentInventoryLoadRowLikeCpp, PlayerEquipmentSetLoadRowLikeCpp,
    PlayerGlyphLoadRowLikeCpp, PlayerGuildMembershipLoadRowLikeCpp,
    PlayerHomebindLocationLoadRowLikeCpp, PlayerInitialWorldStateTemplateRowLikeCpp,
    PlayerInitialWorldStateValueRowLikeCpp, PlayerInstanceTimeRestrictionLoadRowLikeCpp,
    PlayerMailLoadRowLikeCpp, PlayerPetAuraEffectLoadRowLikeCpp, PlayerPetAuraLoadRowLikeCpp,
    PlayerPetDeclinedNamesLoadRowLikeCpp, PlayerPetSpellChargeLoadRowLikeCpp,
    PlayerPetSpellCooldownLoadRowLikeCpp, PlayerPetSpellLoadRowLikeCpp,
    PlayerPetStableLoadRowLikeCpp, PlayerReputationLoadRowLikeCpp, PlayerSkillLoadRowLikeCpp,
    PlayerSpellChargeLoadRowLikeCpp, PlayerSpellCooldownLoadRowLikeCpp, PlayerSpellLoadRowLikeCpp,
    PlayerTalentLoadRowLikeCpp, PlayerTraitConfigLoadRowLikeCpp, PlayerTraitEntryLoadRowLikeCpp,
    PlayerTransmogOutfitLoadRowLikeCpp, PlayerUncageItemStateLikeCpp,
    PlayerVoidStorageLoadRowLikeCpp,
};

use super::login_reads::{
    map_inventory_item_row_like_cpp, nonnegative_i32_to_u32_like_cpp,
    nonnegative_i64_to_u64_like_cpp,
};
use crate::field_like_cpp::{FieldRowLikeCpp, NativeFieldLikeCpp};

pub(super) fn map_uncage_item_state_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerUncageItemStateLikeCpp> {
    Ok(PlayerUncageItemStateLikeCpp {
        owner_guid: row.get_nullable_like_cpp(0, "item_instance.owner_guid")?,
        inventory_linked: row.get_like_cpp::<u64>(1, "character_inventory.count")? != 0,
    })
}

pub(super) fn map_realm_character_count_row_like_cpp(row: &[NativeFieldLikeCpp]) -> Result<u8> {
    row.get_like_cpp(0, "characters.count")
}

pub(super) fn map_initial_world_state_template_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerInitialWorldStateTemplateRowLikeCpp> {
    Ok(PlayerInitialWorldStateTemplateRowLikeCpp {
        id: row.get_like_cpp(0, "world_state.ID")?,
        default_value: row.get_like_cpp(1, "world_state.DefaultValue")?,
        map_ids_csv: row.get_string_like_cpp(2, "world_state.MapIDs")?,
        area_ids_csv: row.get_string_like_cpp(3, "world_state.AreaIDs")?,
    })
}

pub(super) fn map_initial_world_state_value_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerInitialWorldStateValueRowLikeCpp> {
    Ok(PlayerInitialWorldStateValueRowLikeCpp {
        id: row.get_like_cpp(0, "world_state_value.Id")?,
        value: row.get_like_cpp(1, "world_state_value.Value")?,
    })
}

pub(super) fn map_account_mount_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<AccountMountLoadRowLikeCpp> {
    Ok(AccountMountLoadRowLikeCpp {
        mount_spell_id: row.get_like_cpp(0, "battlenet_account_mounts.mountSpellId")?,
        flags: row.get_like_cpp(1, "battlenet_account_mounts.flags")?,
    })
}

pub(super) fn map_account_toy_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<AccountToyLoadRowLikeCpp> {
    Ok(AccountToyLoadRowLikeCpp {
        item_id: row.get_like_cpp(0, "battlenet_account_toys.itemId")?,
        is_favorite: row.get_bool_like_cpp(1, "battlenet_account_toys.isFavourite")?,
        has_fanfare: row.get_bool_like_cpp(2, "battlenet_account_toys.hasFanfare")?,
    })
}

pub(super) fn map_account_heirloom_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<AccountHeirloomLoadRowLikeCpp> {
    Ok(AccountHeirloomLoadRowLikeCpp {
        item_id: row.get_like_cpp(0, "battlenet_account_heirlooms.itemId")?,
        flags: row.get_like_cpp(1, "battlenet_account_heirlooms.flags")?,
    })
}

pub(super) fn map_account_mask_block_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<AccountMaskBlockLikeCpp> {
    Ok(AccountMaskBlockLikeCpp {
        block_index: row.get_like_cpp(0, "account_collection.blobIndex")?,
        mask: row.get_like_cpp(1, "account_collection.mask")?,
    })
}

pub(super) fn map_favorite_appearance_id_row_like_cpp(row: &[NativeFieldLikeCpp]) -> Result<u32> {
    row.get_like_cpp(
        0,
        "battlenet_item_favorite_appearances.itemModifiedAppearanceId",
    )
}

pub(super) fn map_battleground_location_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerBattlegroundLocationLoadRowLikeCpp> {
    Ok(PlayerBattlegroundLocationLoadRowLikeCpp {
        x: row.get_nullable_like_cpp(2, "character_battleground_data.joinX")?,
        y: row.get_nullable_like_cpp(3, "character_battleground_data.joinY")?,
        z: row.get_nullable_like_cpp(4, "character_battleground_data.joinZ")?,
        orientation: row.get_nullable_like_cpp(5, "character_battleground_data.joinO")?,
        map_id: row.get_nullable_like_cpp(6, "character_battleground_data.joinMapId")?,
    })
}

pub(super) fn map_homebind_location_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerHomebindLocationLoadRowLikeCpp> {
    Ok(PlayerHomebindLocationLoadRowLikeCpp {
        map_id: row.get_nullable_like_cpp(0, "character_homebind.mapId")?,
        area_id: row.get_nullable_like_cpp(1, "character_homebind.zoneId")?,
        x: row.get_nullable_like_cpp(2, "character_homebind.posX")?,
        y: row.get_nullable_like_cpp(3, "character_homebind.posY")?,
        z: row.get_nullable_like_cpp(4, "character_homebind.posZ")?,
        orientation: row.get_nullable_like_cpp(5, "character_homebind.orientation")?,
    })
}

pub(super) fn map_guild_membership_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerGuildMembershipLoadRowLikeCpp> {
    Ok(PlayerGuildMembershipLoadRowLikeCpp {
        guild_id: row.get_nullable_like_cpp(0, "guild_member.guildid")?,
    })
}

pub(super) fn map_mail_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerMailLoadRowLikeCpp> {
    Ok(PlayerMailLoadRowLikeCpp {
        mail_id: row.get_like_cpp(0, "mail.id")?,
        message_type: row.get_like_cpp(1, "mail.messageType")?,
        sender: row.get_like_cpp(2, "mail.sender")?,
        receiver: row.get_like_cpp(3, "mail.receiver")?,
        subject: row.get_string_like_cpp(4, "mail.subject")?,
        body: row.get_string_like_cpp(5, "mail.body")?,
        expire_time: row.get_like_cpp(6, "mail.expire_time")?,
        deliver_time: row.get_like_cpp(7, "mail.deliver_time")?,
        money: row.get_like_cpp(8, "mail.money")?,
        cod: row.get_like_cpp(9, "mail.cod")?,
        checked_flags: row.get_like_cpp(10, "mail.checked")?,
        stationery_id: row.get_like_cpp(11, "mail.stationery")?,
        template_id: row.get_like_cpp(12, "mail.mailTemplateId")?,
    })
}

pub(super) fn map_customization_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerCustomizationLoadRowLikeCpp> {
    Ok(PlayerCustomizationLoadRowLikeCpp {
        option_id: row.get_like_cpp(0, "character_customizations.chrCustomizationOptionID")?,
        choice_id: row.get_like_cpp(1, "character_customizations.chrCustomizationChoiceID")?,
    })
}

pub(super) fn map_declined_names_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerDeclinedNamesLoadRowLikeCpp> {
    Ok(PlayerDeclinedNamesLoadRowLikeCpp {
        names: [
            row.get_string_like_cpp(0, "character_declinedname.genitive")?,
            row.get_string_like_cpp(1, "character_declinedname.dative")?,
            row.get_string_like_cpp(2, "character_declinedname.accusative")?,
            row.get_string_like_cpp(3, "character_declinedname.instrumental")?,
            row.get_string_like_cpp(4, "character_declinedname.prepositional")?,
        ],
    })
}

pub(super) fn collect_achievement_data_rows_like_cpp(
    result: crate::SqlResult,
) -> Result<PlayerAchievementDataLoadLikeCpp> {
    let mut completed_achievements = Vec::new();
    let mut loot_money_criteria_progress = None;
    let decoded = crate::result::collect_rows_like_cpp(result, "character_achievement", |row| {
        let kind: i32 = row.get_like_cpp(0, "achievement_data.kind")?;
        let entry_id: u32 = row.get_like_cpp(1, "achievement_data.id")?;
        let counter: u64 = row.get_like_cpp(2, "achievement_data.counter")?;
        let signed_date: i64 = row.get_like_cpp(3, "achievement_data.date")?;
        let date = u64::try_from(signed_date)
            .map_err(|_| anyhow::anyhow!("achievement-data row date is negative"))?;
        Ok((kind, entry_id, counter, date))
    })?;
    for (kind, entry_id, counter, date) in decoded {
        match kind {
            0 => completed_achievements.push(PlayerAchievementCompletionLoadRowLikeCpp {
                achievement_id: entry_id,
                date,
            }),
            1 if entry_id == LOOT_MONEY_CRITERION && loot_money_criteria_progress.is_none() => {
                loot_money_criteria_progress = Some(PlayerCriteriaProgressLoadRowLikeCpp {
                    criteria_id: entry_id,
                    counter,
                    date,
                });
            }
            _ => bail!("achievement-data row kind or criteria id is invalid"),
        }
    }
    Ok(PlayerAchievementDataLoadLikeCpp {
        completed_achievements,
        loot_money_criteria_progress,
    })
}

pub(super) fn map_instance_time_restriction_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerInstanceTimeRestrictionLoadRowLikeCpp> {
    Ok(PlayerInstanceTimeRestrictionLoadRowLikeCpp {
        instance_id: row.get_like_cpp(0, "account_instance_times.instanceId")?,
        release_time: row.get_like_cpp(1, "account_instance_times.releaseTime")?,
    })
}

pub(super) fn map_spell_cooldown_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerSpellCooldownLoadRowLikeCpp> {
    Ok(PlayerSpellCooldownLoadRowLikeCpp {
        spell_id: row.get_like_cpp(0, "character_spell_cooldown.spell")?,
        item_id: row.get_like_cpp(1, "character_spell_cooldown.item")?,
        cooldown_end: row.get_like_cpp(2, "character_spell_cooldown.time")?,
        category_id: row.get_like_cpp(3, "character_spell_cooldown.categoryId")?,
        category_end: row.get_like_cpp(4, "character_spell_cooldown.categoryEnd")?,
    })
}

pub(super) fn map_spell_charge_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerSpellChargeLoadRowLikeCpp> {
    Ok(PlayerSpellChargeLoadRowLikeCpp {
        category_id: row.get_like_cpp(0, "character_spell_charges.categoryId")?,
        recharge_start: row.get_like_cpp(1, "character_spell_charges.rechargeStart")?,
        recharge_end: row.get_like_cpp(2, "character_spell_charges.rechargeEnd")?,
    })
}

pub(super) fn map_trait_entry_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerTraitEntryLoadRowLikeCpp> {
    Ok(PlayerTraitEntryLoadRowLikeCpp {
        trait_config_id: row.get_nullable_like_cpp(0, "character_trait_entry.traitConfigId")?,
        trait_node_id: row.get_nullable_like_cpp(1, "character_trait_entry.traitNodeId")?,
        trait_node_entry_id: row
            .get_nullable_like_cpp(2, "character_trait_entry.traitNodeEntryId")?,
        rank: row.get_nullable_like_cpp(3, "character_trait_entry.rank")?,
        granted_ranks: row.get_nullable_like_cpp(4, "character_trait_entry.grantedRanks")?,
    })
}

pub(super) fn map_trait_config_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerTraitConfigLoadRowLikeCpp> {
    Ok(PlayerTraitConfigLoadRowLikeCpp {
        id: row.get_nullable_like_cpp(0, "character_trait_config.traitConfigId")?,
        config_type: row.get_nullable_like_cpp(1, "character_trait_config.type")?,
        chr_specialization_id: row
            .get_nullable_like_cpp(2, "character_trait_config.chrSpecializationId")?,
        combat_config_flags: row
            .get_nullable_like_cpp(3, "character_trait_config.combatConfigFlags")?,
        local_identifier: row.get_nullable_like_cpp(4, "character_trait_config.localIdentifier")?,
        skill_line_id: row.get_nullable_like_cpp(5, "character_trait_config.skillLineId")?,
        trait_system_id: row.get_nullable_like_cpp(6, "character_trait_config.traitSystemId")?,
        name: row.get_nullable_string_like_cpp(7, "character_trait_config.name")?,
    })
}

pub(super) fn map_pet_stable_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerPetStableLoadRowLikeCpp> {
    Ok(PlayerPetStableLoadRowLikeCpp {
        pet_number: row.get_like_cpp(0, "character_pet.id")?,
        creature_id: row.get_like_cpp(1, "character_pet.entry")?,
        display_id: row.get_like_cpp(2, "character_pet.modelid")?,
        level: row.get_like_cpp(3, "character_pet.level")?,
        experience: row.get_like_cpp(4, "character_pet.exp")?,
        react_state: row.get_like_cpp(5, "character_pet.Reactstate")?,
        slot: row.get_like_cpp(6, "character_pet.slot")?,
        name: row.get_string_like_cpp(7, "character_pet.name")?,
        was_renamed: row.get_like_cpp::<u8>(8, "character_pet.renamed")? != 0,
        health: row.get_like_cpp(9, "character_pet.curhealth")?,
        mana: row.get_like_cpp(10, "character_pet.curmana")?,
        action_bar: row.get_string_like_cpp(11, "character_pet.abdata")?,
        last_save_time: row.get_like_cpp(12, "character_pet.savetime")?,
        created_by_spell_id: row.get_like_cpp(13, "character_pet.CreatedBySpell")?,
        pet_type: row.get_like_cpp(14, "character_pet.PetType")?,
        specialization_id: row.get_like_cpp(15, "character_pet.specialization")?,
    })
}

pub(super) fn map_pet_aura_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerPetAuraLoadRowLikeCpp> {
    Ok(PlayerPetAuraLoadRowLikeCpp {
        caster_guid_binary: row.get_bytes_like_cpp(0, "pet_aura.casterGuid")?,
        spell_id: row.get_like_cpp(1, "pet_aura.spell")?,
        effect_mask: row.get_like_cpp(2, "pet_aura.effectMask")?,
        recalculate_mask: row.get_like_cpp(3, "pet_aura.recalculateMask")?,
        difficulty: row.get_like_cpp(4, "pet_aura.difficulty")?,
        stack_count: row.get_like_cpp(5, "pet_aura.stackCount")?,
        max_duration_ms: row.get_like_cpp(6, "pet_aura.maxDuration")?,
        remain_time_ms: row.get_like_cpp(7, "pet_aura.remainTime")?,
        remain_charges: row.get_like_cpp(8, "pet_aura.remainCharges")?,
    })
}

pub(super) fn map_pet_aura_effect_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerPetAuraEffectLoadRowLikeCpp> {
    Ok(PlayerPetAuraEffectLoadRowLikeCpp {
        caster_guid_binary: row.get_bytes_like_cpp(0, "pet_aura_effect.casterGuid")?,
        spell_id: row.get_like_cpp(1, "pet_aura_effect.spell")?,
        effect_mask: row.get_like_cpp(2, "pet_aura_effect.effectMask")?,
        effect_index: row.get_like_cpp(3, "pet_aura_effect.effectIndex")?,
        amount: row.get_like_cpp(4, "pet_aura_effect.amount")?,
        base_amount: row.get_like_cpp(5, "pet_aura_effect.baseAmount")?,
    })
}

pub(super) fn map_pet_spell_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerPetSpellLoadRowLikeCpp> {
    Ok(PlayerPetSpellLoadRowLikeCpp {
        spell_id: row.get_like_cpp(0, "pet_spell.spell")?,
        active: row.get_like_cpp(1, "pet_spell.active")?,
    })
}

pub(super) fn map_pet_spell_cooldown_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerPetSpellCooldownLoadRowLikeCpp> {
    Ok(PlayerPetSpellCooldownLoadRowLikeCpp {
        spell_id: row.get_like_cpp(0, "pet_spell_cooldown.spell")?,
        cooldown_end_unix_secs: row.get_like_cpp(1, "pet_spell_cooldown.time")?,
        category_id: row.get_like_cpp(2, "pet_spell_cooldown.categoryId")?,
        category_end_unix_secs: row.get_like_cpp(3, "pet_spell_cooldown.categoryEnd")?,
    })
}

pub(super) fn map_pet_spell_charge_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerPetSpellChargeLoadRowLikeCpp> {
    Ok(PlayerPetSpellChargeLoadRowLikeCpp {
        category_id: row.get_like_cpp(0, "pet_spell_charges.categoryId")?,
        recharge_start_unix_secs: row.get_like_cpp(1, "pet_spell_charges.rechargeStart")?,
        recharge_end_unix_secs: row.get_like_cpp(2, "pet_spell_charges.rechargeEnd")?,
    })
}

pub(super) fn map_pet_declined_names_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerPetDeclinedNamesLoadRowLikeCpp> {
    Ok(PlayerPetDeclinedNamesLoadRowLikeCpp {
        names: [
            row.get_string_like_cpp(0, "character_pet_declinedname.genitive")?,
            row.get_string_like_cpp(1, "character_pet_declinedname.dative")?,
            row.get_string_like_cpp(2, "character_pet_declinedname.accusative")?,
            row.get_string_like_cpp(3, "character_pet_declinedname.instrumental")?,
            row.get_string_like_cpp(4, "character_pet_declinedname.prepositional")?,
        ],
    })
}

pub(super) fn map_group_membership_row_like_cpp(row: &[NativeFieldLikeCpp]) -> Result<u32> {
    row.get_like_cpp(0, "group_member.guid")
}

pub(super) fn map_equipment_set_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerEquipmentSetLoadRowLikeCpp> {
    let mut item_low_guids = Vec::with_capacity(19);
    for slot in 0..19 {
        item_low_guids
            .push(row.get_like_cpp(6 + slot, &format!("character_equipmentsets.item{slot}"))?);
    }
    Ok(PlayerEquipmentSetLoadRowLikeCpp {
        set_guid: row.get_like_cpp(0, "character_equipmentsets.setguid")?,
        set_id: row.get_like_cpp(1, "character_equipmentsets.setindex")?,
        name: row.get_string_like_cpp(2, "character_equipmentsets.name")?,
        icon: row.get_string_like_cpp(3, "character_equipmentsets.iconname")?,
        ignore_mask: row.get_like_cpp(4, "character_equipmentsets.ignore_mask")?,
        assigned_spec_index: row
            .get_nullable_like_cpp(5, "character_equipmentsets.AssignedSpecIndex")?
            .unwrap_or(-1),
        item_low_guids,
    })
}

pub(super) fn map_transmog_outfit_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerTransmogOutfitLoadRowLikeCpp> {
    let set_guid = match row.native_field_like_cpp(0)? {
        NativeFieldLikeCpp::Int64(value) => nonnegative_i64_to_u64_like_cpp(value).unwrap_or(0),
        _ => row.get_like_cpp(0, "character_transmog_outfits.setguid")?,
    };
    let ignore_mask = match row.native_field_like_cpp(4)? {
        NativeFieldLikeCpp::Int32(value) => nonnegative_i32_to_u32_like_cpp(value).unwrap_or(0),
        _ => row.get_like_cpp(4, "character_transmog_outfits.ignore_mask")?,
    };
    let mut appearances = Vec::with_capacity(19);
    for slot in 0..19 {
        appearances.push(row.get_like_cpp(
            5 + slot,
            &format!("character_transmog_outfits.appearance{slot}"),
        )?);
    }
    Ok(PlayerTransmogOutfitLoadRowLikeCpp {
        set_guid,
        set_id: row.get_like_cpp(1, "character_transmog_outfits.setindex")?,
        name: row.get_string_like_cpp(2, "character_transmog_outfits.name")?,
        icon: row.get_string_like_cpp(3, "character_transmog_outfits.iconname")?,
        ignore_mask,
        appearances,
        enchants: [
            row.get_like_cpp(24, "character_transmog_outfits.mainHandEnchant")?,
            row.get_like_cpp(25, "character_transmog_outfits.offHandEnchant")?,
        ],
    })
}

pub(super) fn map_cuf_profile_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerCufProfileLoadRowLikeCpp> {
    Ok(PlayerCufProfileLoadRowLikeCpp {
        id: row.get_like_cpp(0, "character_cuf_profiles.id")?,
        name: row.get_string_like_cpp(1, "character_cuf_profiles.name")?,
        frame_height: row.get_like_cpp(2, "character_cuf_profiles.frameHeight")?,
        frame_width: row.get_like_cpp(3, "character_cuf_profiles.frameWidth")?,
        sort_by: row.get_like_cpp(4, "character_cuf_profiles.sortBy")?,
        health_text: row.get_like_cpp(5, "character_cuf_profiles.healthText")?,
        bool_options: row.get_like_cpp(6, "character_cuf_profiles.boolOptions")?,
        top_point: row.get_like_cpp(7, "character_cuf_profiles.topPoint")?,
        bottom_point: row.get_like_cpp(8, "character_cuf_profiles.bottomPoint")?,
        left_point: row.get_like_cpp(9, "character_cuf_profiles.leftPoint")?,
        top_offset: row.get_like_cpp(10, "character_cuf_profiles.topOffset")?,
        bottom_offset: row.get_like_cpp(11, "character_cuf_profiles.bottomOffset")?,
        left_offset: row.get_like_cpp(12, "character_cuf_profiles.leftOffset")?,
    })
}

pub(super) fn map_currency_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerCurrencyLoadRowLikeCpp> {
    Ok(PlayerCurrencyLoadRowLikeCpp {
        currency_id: row.get_like_cpp(0, "character_currency.Currency")?,
        quantity: row.get_like_cpp(1, "character_currency.Quantity")?,
        weekly_quantity: row.get_like_cpp(2, "character_currency.WeeklyQuantity")?,
        tracked_quantity: row.get_like_cpp(3, "character_currency.TrackedQuantity")?,
        increased_cap_quantity: row.get_like_cpp(4, "character_currency.IncreasedCapQuantity")?,
        earned_quantity: row.get_like_cpp(5, "character_currency.EarnedQuantity")?,
        flags: row.get_like_cpp(6, "character_currency.Flags")?,
    })
}

pub(super) fn map_spell_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerSpellLoadRowLikeCpp> {
    Ok(PlayerSpellLoadRowLikeCpp {
        spell_id: row.get_like_cpp(0, "character_spell.spell")?,
        active: row
            .get_nullable_like_cpp(1, "character_spell.active")?
            .unwrap_or(1),
        disabled: row.get_like_cpp(2, "character_spell.disabled")?,
    })
}

pub(super) fn map_spell_favorite_row_like_cpp(row: &[NativeFieldLikeCpp]) -> Result<u32> {
    row.get_like_cpp(0, "character_spell_favorite.spell")
}

pub(super) fn map_skill_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerSkillLoadRowLikeCpp> {
    let value: u16 = row.get_like_cpp(1, "character_skills.value")?;
    Ok(PlayerSkillLoadRowLikeCpp {
        skill_id: row.get_like_cpp(0, "character_skills.skill")?,
        value,
        max: row
            .get_nullable_like_cpp(2, "character_skills.max")?
            .unwrap_or(value),
        profession_slot: row
            .get_nullable_like_cpp(3, "character_skills.professionSlot")?
            .unwrap_or(-1),
    })
}

pub(super) fn map_talent_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerTalentLoadRowLikeCpp> {
    Ok(PlayerTalentLoadRowLikeCpp {
        talent_id: row.get_like_cpp(0, "character_talent.talentId")?,
        rank: row.get_like_cpp(1, "character_talent.talentRank")?,
        talent_group: row.get_like_cpp(2, "character_talent.talentGroup")?,
    })
}

pub(super) fn map_glyph_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerGlyphLoadRowLikeCpp> {
    Ok(PlayerGlyphLoadRowLikeCpp {
        talent_group: row.get_like_cpp(0, "character_glyphs.talentGroup")?,
        glyph_slot: row.get_like_cpp(1, "character_glyphs.glyphSlot")?,
        glyph_id: row.get_like_cpp(2, "character_glyphs.glyphId")?,
    })
}

pub(super) fn map_action_button_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerActionButtonLoadRowLikeCpp> {
    Ok(PlayerActionButtonLoadRowLikeCpp {
        button: row.get_like_cpp(0, "character_action.button")?,
        action: row.get_like_cpp(1, "character_action.action")?,
        button_type: row.get_like_cpp(2, "character_action.type")?,
    })
}

pub(super) fn map_reputation_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerReputationLoadRowLikeCpp> {
    Ok(PlayerReputationLoadRowLikeCpp {
        faction_id: row.get_like_cpp(0, "character_reputation.faction")?,
        standing: row.get_like_cpp(1, "character_reputation.standing")?,
        flags: row.get_like_cpp(2, "character_reputation.flags")?,
    })
}

pub(super) fn map_character_aura_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerCharacterAuraLoadRowLikeCpp> {
    Ok(PlayerCharacterAuraLoadRowLikeCpp {
        caster_guid_binary: row.get_bytes_like_cpp(0, "character_aura.casterGuid")?,
        item_guid_binary: row.get_bytes_like_cpp(1, "character_aura.itemGuid")?,
        spell_id: row.get_like_cpp(2, "character_aura.spell")?,
        effect_mask: row.get_like_cpp(3, "character_aura.effectMask")?,
        recalculate_mask: row.get_like_cpp(4, "character_aura.recalculateMask")?,
        difficulty: row.get_like_cpp(5, "character_aura.difficulty")?,
        stack_count: row.get_like_cpp(6, "character_aura.stackCount")?,
        max_duration_ms: row.get_like_cpp(7, "character_aura.maxDuration")?,
        remain_time_ms: row.get_like_cpp(8, "character_aura.remainTime")?,
        remain_charges: row.get_like_cpp(9, "character_aura.remainCharges")?,
        cast_item_id: row.get_like_cpp(10, "character_aura.castItemId")?,
        cast_item_level: row.get_like_cpp(11, "character_aura.castItemLevel")?,
    })
}

pub(super) fn map_character_aura_effect_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerCharacterAuraEffectLoadRowLikeCpp> {
    Ok(PlayerCharacterAuraEffectLoadRowLikeCpp {
        caster_guid_binary: row.get_bytes_like_cpp(0, "character_aura_effect.casterGuid")?,
        item_guid_binary: row.get_bytes_like_cpp(1, "character_aura_effect.itemGuid")?,
        spell_id: row.get_like_cpp(2, "character_aura_effect.spell")?,
        effect_mask: row.get_like_cpp(3, "character_aura_effect.effectMask")?,
        effect_index: row.get_like_cpp(4, "character_aura_effect.effectIndex")?,
        amount: row.get_like_cpp(5, "character_aura_effect.amount")?,
        base_amount: row.get_like_cpp(6, "character_aura_effect.baseAmount")?,
    })
}

pub(super) fn map_equipment_inventory_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerEquipmentInventoryLoadRowLikeCpp> {
    Ok(PlayerEquipmentInventoryLoadRowLikeCpp {
        slot: row.get_like_cpp(0, "character_inventory.slot")?,
        item: map_inventory_item_row_like_cpp(row, 1)?,
    })
}

pub(super) fn map_bag_inventory_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerBagInventoryLoadRowLikeCpp> {
    Ok(PlayerBagInventoryLoadRowLikeCpp {
        bag_slot: row.get_like_cpp(0, "character_inventory.bag_slot")?,
        inner_slot: row.get_like_cpp(1, "character_inventory.slot")?,
        item: map_inventory_item_row_like_cpp(row, 2)?,
    })
}

pub(super) fn map_void_storage_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerVoidStorageLoadRowLikeCpp> {
    Ok(PlayerVoidStorageLoadRowLikeCpp {
        item_id: row.get_like_cpp(0, "character_void_storage.itemId")?,
        item_entry: row.get_like_cpp(1, "character_void_storage.itemEntry")?,
        slot: row
            .get_nullable_like_cpp(2, "character_void_storage.slot")?
            .unwrap_or(u8::MAX),
        creator_guid: row.get_like_cpp(3, "character_void_storage.creatorGuid")?,
        fixed_scaling_level: row.get_like_cpp(4, "character_void_storage.fixedScalingLevel")?,
        random_properties_id: row.get_like_cpp(5, "character_void_storage.randomBonusListId")?,
        random_properties_seed: row.get_like_cpp(6, "character_void_storage.randomSeed")?,
        context: row.get_like_cpp(7, "character_void_storage.context")?,
    })
}

pub(super) fn map_corpse_location_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PlayerCorpseLocationLoadRow> {
    Ok(PlayerCorpseLocationLoadRow {
        map_id: row.get_nullable_like_cpp(0, "corpse.mapId")?,
        x: row.get_nullable_like_cpp(1, "corpse.posX")?,
        y: row.get_nullable_like_cpp(2, "corpse.posY")?,
        z: row.get_nullable_like_cpp(3, "corpse.posZ")?,
        orientation: row.get_nullable_like_cpp(4, "corpse.orientation")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field_like_cpp::NativeFieldLikeCpp as Native;

    #[test]
    fn account_collection_decoders_accept_unsigned_mysql_widths_and_fail_closed() {
        // battlenet_account_mounts.mountSpellId is INT UNSIGNED -> i32.
        let mount =
            map_account_mount_row_like_cpp(&[Native::UInt32(32235), Native::UInt8(1)]).unwrap();
        assert_eq!(mount.mount_spell_id, 32235);
        assert_eq!(mount.flags, 1);

        // battlenet_item_appearances.blobIndex is SMALLINT UNSIGNED -> u32.
        let block =
            map_account_mask_block_row_like_cpp(&[Native::UInt16(12), Native::UInt32(0xDEAD_BEEF)])
                .unwrap();
        assert_eq!(block.block_index, 12);
        assert_eq!(block.mask, 0xDEAD_BEEF);

        let toy =
            map_account_toy_row_like_cpp(&[Native::Int32(54321), Native::Int8(1), Native::Null])
                .unwrap();
        assert!(toy.is_favorite);
        assert!(!toy.has_fanfare);

        assert!(
            map_account_mount_row_like_cpp(&[
                Native::Unsupported("NEWDECIMAL".into()),
                Native::UInt8(0),
            ])
            .is_err()
        );
    }

    #[test]
    fn character_and_pet_aura_decoders_preserve_raw_non_utf8_binary_guids() {
        let raw_guid = vec![
            0xFF, 0x80, 0x00, 0x01, 0xFE, 0xED, 0xFA, 0xCE, 1, 2, 3, 4, 5, 6, 7, 8,
        ];
        let aura = map_character_aura_row_like_cpp(&[
            Native::Binary(raw_guid.clone()),
            Native::Binary(vec![0u8; 16]),
            Native::UInt32(133),
            Native::UInt32(7),
            Native::UInt32(0),
            Native::UInt8(0),
            Native::UInt8(1),
            Native::Int32(30_000),
            Native::Int32(15_000),
            Native::UInt8(0),
            Native::UInt32(0),
            Native::Int32(0),
        ])
        .unwrap();
        assert_eq!(aura.caster_guid_binary, raw_guid);
        assert_eq!(aura.spell_id, 133);

        let pet_spell =
            map_pet_spell_row_like_cpp(&[Native::UInt32(17253), Native::UInt32(193)]).unwrap();
        assert_eq!(pet_spell.active, 193);
        assert!(map_pet_spell_row_like_cpp(&[Native::UInt32(17253), Native::UInt32(300)]).is_err());
    }
}
